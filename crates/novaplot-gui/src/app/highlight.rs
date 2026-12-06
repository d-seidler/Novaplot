//! Workspace selection projections. Views consume one decision per window pass.
//! The project renderer never sees these overlays.

#[cfg(test)]
mod tests;

use super::*;
use novaplot_session::prefs::{PlotLinks, Relatives};
use novaplot_session::{DocId, FrameState, PlotRef, RowSelection, Workbook};

/// The selection and its visible projections for one window pass.
#[derive(Default)]
pub(super) struct HighlightState {
    /// Active graph for the selection and plotted-column key.
    pub(super) graph: Option<usize>,
    /// Direct graph targets, primary first.
    pub(super) paths: Vec<ObjectPath>,
    pub(super) hover_docs: Vec<DocId>,
    columns: Vec<(DocId, String)>,
    hover_columns: Vec<(DocId, String)>,
    /// Related frame owners and the explanation shown in the document lists.
    pub(super) docs: Vec<(DocId, String)>,
    /// Row brush from the session at the start of the pass.
    pub(super) rows: Option<RowSelection>,
    picked: Option<PlotRef>,
    link_rows: bool,
    /// Scroll the visible source worksheet on this pass.
    pub(super) reveal: bool,
    /// First source and its persistent peers for the status bar.
    pub(super) source: Option<PlotRef>,
    pub(super) peers: Vec<PlotRef>,
    emphasis: bool,
    opacity: f32,
}

impl NovaplotApp {
    /// Esc dismisses the active graph selection. The menu's Select parent still walks the tree.
    pub(super) fn escape_clears_highlights(&self, ctx: &egui::Context) -> bool {
        let escape = ctx.input(|i| {
            i.raw.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    }
                )
            })
        });
        escape && (self.session.row_selection.is_some() || !self.session.selection.0.is_empty())
    }

    /// Ends highlights owned by the departing canvas and switches the active folder.
    pub(super) fn set_canvas_folder(&mut self, folder: String) {
        if self.current_folder == folder {
            return;
        }
        let departing: Vec<_> = self
            .session
            .project
            .frames_in(&self.current_folder)
            .into_iter()
            .filter(|(_, f)| f.state != FrameState::Hidden)
            .map(|(id, _)| id)
            .collect();
        self.clear_graph_highlights(&departing);
        self.canvas.selected.retain(|d| !departing.contains(d));
        self.canvas.focused = self.canvas.focused.filter(|d| !departing.contains(d));
        self.canvas.flash = None;
        self.hover = Default::default();
        self.current_folder = folder;
    }

    /// Clears edit targets in graphs leaving or entering the tile layout.
    pub(super) fn clear_graph_highlights(&mut self, frames: &[DocId]) {
        if let Some(g) = self.session.active_graph
            && self
                .session
                .project
                .graphs
                .get(g)
                .is_some_and(|g| frames.contains(&g.doc.id))
        {
            let _ = self.session.select(g, ObjectPath::root());
        }
        let row_here = self.session.row_selection.as_ref().is_some_and(|r| {
            let p = &self.session.project;
            r.picked_on.as_ref().is_some_and(|(name, _, _)| {
                p.graphs
                    .iter()
                    .any(|g| &g.name == name && frames.contains(&g.doc.id))
            }) || p
                .source_sheet(&r.sheet)
                .and_then(|w| p.frame_owner(w.doc.id))
                .is_some_and(|id| frames.contains(&id))
        });
        if row_here {
            self.session.clear_row_selection();
        }
    }
}

/// Whether emphasis has a visible target in the active graph, also used by command availability.
pub(crate) fn can_emphasise(s: &Session) -> bool {
    let Some(graph) = s.active_graph.and_then(|g| s.project.graphs.get(g)) else {
        return false;
    };
    if std::iter::once(&s.selection)
        .chain(&s.also_selected)
        .any(|p| plot_of(p).is_some())
    {
        return true;
    }
    let Some(rows) = &s.row_selection else {
        return false;
    };
    graph.layers.iter().enumerate().any(|(li, l)| {
        l.plots.iter().enumerate().any(|(pi, plot)| {
            let direct = rows.picked_on.as_ref().is_some_and(|(name, layer, index)| {
                name == &graph.name && (*layer, *index) == (li, pi)
            });
            rows_visible(
                &s.project,
                rows,
                plot,
                s.prefs.get().plot_links != PlotLinks::Off,
                direct,
            )
        })
    })
}

fn rows_visible(
    project: &Project,
    rows: &RowSelection,
    plot: &novaplot_plot::Plot,
    links: bool,
    direct: bool,
) -> bool {
    (links || direct)
        && project
            .source_sheet(&plot.source)
            .is_some_and(|s| s.name == rows.sheet)
}

fn include<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

impl HighlightState {
    /// Resolves persistent lineage and pointer feedback without changing the session.
    pub(super) fn resolve(
        s: &Session,
        frames: &[DocId],
        hover: Option<&linked_hover::Linked>,
        presenting: bool,
    ) -> Self {
        if presenting {
            return Self::default();
        }
        let p = &s.project;
        let prefs = s.prefs.get();
        let paths = s.selected();
        let picked = s.row_selection.as_ref().and_then(|rows| {
            let (name, layer, plot) = rows.picked_on.as_ref()?;
            let graph = p.graphs.iter().find(|g| &g.name == name)?;
            let source = &graph.layers.get(*layer)?.plots.get(*plot)?.source;
            (p.source_sheet(source)?.name == rows.sheet).then_some(PlotRef {
                graph: graph.doc.id,
                layer: *layer,
                plot: *plot,
            })
        });
        let mut sources = related::selected_plots(p, s.active_graph, &paths);
        let source = sources.first().copied();
        if let Some(plot) = picked {
            include(&mut sources, plot);
        }
        let mut out = Self {
            paths,
            source,
            graph: s.active_graph,
            rows: s.row_selection.clone(),
            picked,
            link_rows: prefs.plot_links != PlotLinks::Off,
            reveal: prefs.plot_links == PlotLinks::Reveal,
            emphasis: prefs.emphasis_dims,
            opacity: prefs.dim_strength.clamp(0, 100) as f32 / 100.0,
            ..Self::default()
        };
        let everywhere = prefs.selection_relatives == Relatives::Everywhere;
        if everywhere {
            out.docs = related::related_docs(p, frames);
        }
        let mut docs = Vec::new();
        if prefs.selection_relatives != Relatives::Off {
            out.peers = related::peers(p, &sources, prefs.selection_relatives == Relatives::View);
            if everywhere {
                for r in &out.peers {
                    if !sources.iter().any(|s| s.graph == r.graph) {
                        include(&mut docs, r.graph);
                    }
                }
            }
        }
        for r in &sources {
            for (sheet, name, role) in p.columns_of_plot(*r) {
                if everywhere {
                    include(&mut docs, sheet);
                    if role == novaplot_plot::PlotRole::Y {
                        for result in p.results_from(sheet, &[&name]) {
                            include(&mut docs, result);
                        }
                    }
                }
                if out.link_rows {
                    include(&mut out.columns, (sheet, name));
                }
            }
        }
        let mut mark_doc = |id, reason: &str| {
            let owner = p.frame_owner(id).unwrap_or(id);
            if !frames.contains(&owner) && !out.docs.iter().any(|(d, _)| *d == owner) {
                out.docs.push((owner, reason.to_owned()));
            }
        };
        for d in docs {
            mark_doc(d, "Related to the selected plot");
        }
        if let Some(link) = hover.filter(|_| prefs.link_hover) {
            out.hover_columns.clone_from(&link.columns);
            for &d in &link.docs {
                include(&mut out.hover_docs, p.frame_owner(d).unwrap_or(d));
            }
        }
        out
    }

    /// Supplies a graph's view overlays and primary editing target.
    pub(super) fn apply_graph(
        &self,
        project: &Project,
        i: usize,
        view: &mut ViewState,
    ) -> Option<&ObjectPath> {
        let graph = project.graphs.get(i)?;
        let paths = if self.graph == Some(i) {
            &self.paths[..]
        } else {
            &[]
        };
        view.also_selected = paths.get(1..).unwrap_or_default().to_vec();
        view.related_plots = self
            .peers
            .iter()
            .filter(|r| r.graph == graph.doc.id)
            .map(|r| (r.layer, r.plot))
            .collect();
        // The picked plot redraws its own row geometry. Other plots project the worksheet link.
        view.row_marks.clear();
        view.picked_plot = self
            .picked
            .filter(|r| r.graph == graph.doc.id)
            .map(|r| (r.layer, r.plot));
        if let Some(rows) = &self.rows {
            for (li, layer) in graph.layers.iter().enumerate() {
                for (pi, plot) in layer.plots.iter().enumerate() {
                    if rows_visible(
                        project,
                        rows,
                        plot,
                        self.link_rows,
                        view.picked_plot == Some((li, pi)),
                    ) {
                        view.row_marks.push((li, pi, rows.rows.clone()));
                    }
                }
            }
        }
        let can_emphasise =
            paths.iter().any(|p| plot_of(p).is_some()) || !view.row_marks.is_empty();
        view.emphasis_default = self.emphasis && can_emphasise;
        view.dim_opacity = self.opacity;
        if !can_emphasise {
            view.emphasis = None;
        }
        paths.first().filter(|p| !p.0.is_empty())
    }

    /// Supplies worksheet overlays without changing its editing range.
    pub(super) fn apply_sheet(&self, project: &Project, wb: &Workbook, grid: &mut GridState) {
        grid.plotted =
            workbook_view::plot_markers(self.graph.and_then(|i| project.graphs.get(i)), &[], wb);
        for (marker, col) in grid.plotted.iter_mut().zip(&wb.columns) {
            let matches =
                |(id, name): &(DocId, String)| *id == wb.doc.id && name == &col.meta.short_name;
            marker.selected = self.columns.iter().any(matches);
            marker.related = marker.selected || self.hover_columns.iter().any(matches);
        }
        let rows = self
            .rows
            .as_ref()
            .filter(|rows| self.link_rows && self.picked.is_some() && rows.sheet == wb.name);
        grid.project_rows(rows.map_or(&[], |r| r.rows.as_slice()), self.reveal);
    }
}
