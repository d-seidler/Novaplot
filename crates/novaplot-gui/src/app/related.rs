//! The frames selected on the canvas, as the rest of the window shows them: the project
//! panel selects the same documents, and the workbooks that feed a selected graph are
//! highlighted in the second colour ([`crate::theme::Tokens::related`]) in the project panel,
//! the canvas inspector, the minimap and as an outline of their frames. Clicks on document
//! rows of both panels select frames ([`CanvasState::click_doc`]; Shift toggles).
//!
//! A selected plot shows its relatives (SI-02): the plots elsewhere that show the same Y data
//! ([`peers`], outlined in their graphs) and the line of the status bar naming its
//! data, those graphs and the results made from it ([`plot_relatives`]); for selected
//! worksheet columns the graphs that plot them ([`column_relatives`]).

use super::canvas::CanvasState;
use super::*;
use novaplot_plot::PlotRole;
use novaplot_session::{DocId, DocRef, PlotRef};

/// The documents related to the frames `selected` on the canvas, with the tooltip line of
/// each: the workbooks (their frame owners) that the selected graphs plot, in the order of the
/// selection. Documents that are selected themselves are left out (they keep the selection
/// highlight).
pub(super) fn related_docs(project: &Project, selected: &[DocId]) -> Vec<(DocId, String)> {
    let mut out: Vec<(DocId, Vec<&str>)> = Vec::new();
    for &id in selected {
        let Some(graph) = project.graph(id) else {
            continue;
        };
        for source in project.sources_of_graph(id) {
            if selected.contains(&source) {
                continue;
            }
            match out.iter_mut().find(|(d, _)| *d == source) {
                Some((_, graphs)) => graphs.push(&graph.name),
                None => out.push((source, vec![graph.name.as_str()])),
            }
        }
    }
    out.into_iter()
        .map(|(d, graphs)| {
            let line = match graphs.as_slice() {
                [one] => format!("Data for the selected graph {one}"),
                more => format!("Data for the selected graphs {}", more.join(", ")),
            };
            (d, line)
        })
        .collect()
}

/// The selected plots of graph `graph` (index) as references; `selected` are the selected
/// paths ([`Session::selected`]).
pub(super) fn selected_plots(
    project: &Project,
    graph: Option<usize>,
    selected: &[ObjectPath],
) -> Vec<PlotRef> {
    let Some(g) = graph.and_then(|g| project.graphs.get(g)) else {
        return Vec::new();
    };
    let mut out: Vec<PlotRef> = Vec::new();
    for (layer, plot) in selected.iter().filter_map(plot_of) {
        let exists = g.layers.get(layer).is_some_and(|l| plot < l.plots.len());
        let r = PlotRef {
            graph: g.doc.id,
            layer,
            plot,
        };
        if exists && !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// The (sheet, column) of the Y data of plot `r`, if it has one.
fn y_column(project: &Project, r: PlotRef) -> Option<(DocId, String)> {
    project
        .columns_of_plot(r)
        .into_iter()
        .find(|(_, _, role)| *role == PlotRole::Y)
        .map(|(sheet, col, _)| (sheet, col))
}

/// Peers sharing the same Y data, optionally confined to each source's graph.
pub(super) fn peers(project: &Project, sel: &[PlotRef], local: bool) -> Vec<PlotRef> {
    let mut out: Vec<PlotRef> = Vec::new();
    for &r in sel {
        let Some((sheet, col)) = y_column(project, r) else {
            continue;
        };
        for p in project.plots_using(sheet, &[col.as_str()]) {
            if (!local || r.graph == p.graph)
                && !sel.contains(&p)
                && !out.contains(&p)
                && y_column(project, p).is_some_and(|(s, c)| s == sheet && c == col)
            {
                out.push(p);
            }
        }
    }
    out
}

/// One piece of the relatives line in the status bar (SI-02).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum RelPart {
    /// Plain text.
    Text(String),
    /// A name to click: runs `cmd` if given, else opens (selects the frame of) `tab`;
    /// Ctrl/⌘-click opens `tab` beside the others.
    Link {
        /// The name shown.
        text: String,
        /// The document it stands for.
        tab: Tab,
        /// The command a plain click runs instead of opening `tab`.
        cmd: Option<Cmd>,
    },
}

/// The tab of document `id` (a graph or a sheet).
fn tab_of(project: &Project, id: DocId) -> Option<Tab> {
    match project.find(id)? {
        DocRef::Graph(i) => Some(Tab::Graph(i)),
        DocRef::Sheet(i) => Some(Tab::Workbook(i)),
        DocRef::Note(_) => None,
    }
}

/// Appends `prefix` and one link per document of `docs` (with an optional count), separated
/// by commas.
fn push_links(out: &mut Vec<RelPart>, prefix: &str, docs: &[(DocId, usize)], project: &Project) {
    let mut first = true;
    for &(id, n) in docs {
        let Some(tab) = tab_of(project, id) else {
            continue;
        };
        let name = match tab {
            Tab::Graph(i) => project.graphs[i].name.clone(),
            Tab::Workbook(i) => project.workbooks[i].name.clone(),
            _ => continue,
        };
        out.push(RelPart::Text(if first {
            prefix.to_owned()
        } else {
            ", ".to_owned()
        }));
        first = false;
        out.push(RelPart::Link {
            text: name,
            tab,
            cmd: None,
        });
        if n > 1 {
            out.push(RelPart::Text(format!(" ({n})")));
        }
    }
}

/// The relatives line of selected plot `plot`: its data (a link that goes to the columns),
/// the other graphs that show the same Y data (`related`, see [`peers`]) and the
/// result sheets made from that column: "Data: Book1 B vs A · also in Graph3 · results
/// Smooth1".
pub(super) fn plot_relatives(
    project: &Project,
    plot: PlotRef,
    related: &[PlotRef],
) -> Vec<RelPart> {
    let cols = project.columns_of_plot(plot);
    let col = |role: PlotRole| cols.iter().find(|(_, _, r)| *r == role);
    let Some((sheet, y, _)) = col(PlotRole::Y) else {
        return Vec::new();
    };
    let Some(Tab::Workbook(b)) = tab_of(project, *sheet) else {
        return Vec::new();
    };
    let data = match col(PlotRole::X) {
        Some((_, x, _)) => format!("{} {y} vs {x}", project.workbooks[b].name),
        None => format!("{} {y}", project.workbooks[b].name),
    };
    let mut out = vec![
        RelPart::Text("Data: ".into()),
        RelPart::Link {
            text: data,
            tab: Tab::Workbook(b),
            cmd: Some(Cmd::GoToData),
        },
    ];
    let mut graphs: Vec<(DocId, usize)> = Vec::new();
    for r in related.iter().filter(|r| r.graph != plot.graph) {
        if !graphs.iter().any(|(g, _)| *g == r.graph) {
            graphs.push((r.graph, 1));
        }
    }
    push_links(&mut out, " · also in ", &graphs, project);
    let results: Vec<(DocId, usize)> = project
        .results_from(*sheet, &[y.as_str()])
        .into_iter()
        .map(|d| (d, 1))
        .collect();
    push_links(&mut out, " · results ", &results, project);
    out
}

/// The relatives line of the columns `cols` (indices) selected in sheet `book`: the graphs
/// that plot them, with the number of plots where more than one: "Plotted in Graph1 (2),
/// Graph3"; "Not plotted" if none does.
pub(super) fn column_relatives(project: &Project, book: usize, cols: &[usize]) -> Vec<RelPart> {
    let Some(wb) = project.workbooks.get(book) else {
        return Vec::new();
    };
    let names: Vec<&str> = cols
        .iter()
        .filter_map(|&c| Some(wb.columns.get(c)?.meta.short_name.as_str()))
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    let mut graphs: Vec<(DocId, usize)> = Vec::new();
    for r in project.plots_using(wb.doc.id, &names) {
        match graphs.iter_mut().find(|(g, _)| *g == r.graph) {
            Some((_, n)) => *n += 1,
            None => graphs.push((r.graph, 1)),
        }
    }
    if graphs.is_empty() {
        return vec![RelPart::Text("Not plotted".into())];
    }
    let mut out = Vec::new();
    push_links(&mut out, "Plotted in ", &graphs, project);
    out
}

/// The tooltip line of document `id` if it is in `related` (see [`related_docs`]).
pub(super) fn related_line(related: &[(DocId, String)], id: DocId) -> Option<&str> {
    related
        .iter()
        .find(|(d, _)| *d == id)
        .map(|(_, line)| line.as_str())
}

/// The frame owner of the document of entry `item` (workbook, graph or note); `None` for
/// other entries (sheets, graph parts).
pub(super) fn entry_doc(project: &Project, item: PanelItem) -> Option<DocId> {
    let id = match item {
        PanelItem::Book(b) => project.workbooks.get(b)?.doc.id,
        PanelItem::Graph(g) => project.graphs.get(g)?.doc.id,
        PanelItem::Note(n) => project.notes.get(n)?.doc.id,
        _ => return None,
    };
    project.frame_owner(id)
}

/// The frame of the document of entry `item` ([`entry_doc`]) if it is on the canvas of
/// `folder`: the entries whose selection is the selection of frames there.
pub(super) fn framed_doc(project: &Project, item: PanelItem, folder: &str) -> Option<DocId> {
    entry_doc(project, item).filter(|&id| super::canvas_mode::on_canvas(project, id, folder))
}

/// Whether the project panel shows `item` as selected, with `clicked` the entry clicked
/// last and `also` the entries of the frames selected on the canvas
/// ([`NovaplotApp::canvas_panel_items`]). While `clicked` is a document on the canvas
/// (`framed`), document entries are selected exactly when their frames are.
pub(super) fn shown_selected(
    s: &Session,
    clicked: Option<PanelItem>,
    framed: bool,
    also: &[PanelItem],
    item: PanelItem,
) -> bool {
    let doc = matches!(
        item,
        PanelItem::Book(_) | PanelItem::Graph(_) | PanelItem::Note(_)
    );
    (!(framed && doc) && panel_selected(s, clicked, item)) || also.contains(&item)
}

impl CanvasState {
    /// A click on the row of a document in the project panel or the canvas inspector, with
    /// `id` its frame on the shown canvas ([`framed_doc`]): selects that frame alone, or with
    /// `toggle` (Shift held) adds it to the selection or takes it out, as Shift-click on the
    /// canvas does. A document without a frame there ends the selection of frames. The
    /// selection counts as followed, so that the panel keeps its cursor on the clicked row.
    pub(super) fn click_doc(&mut self, id: Option<DocId>, toggle: bool) {
        self.collapsed = match id {
            Some(id) if !toggle && self.selected.len() > 1 && self.selected.contains(&id) => {
                self.selected.clone()
            }
            _ => Vec::new(),
        };
        match (id, toggle) {
            (Some(id), true) => match self.selected.iter().position(|d| *d == id) {
                Some(k) => {
                    self.selected.remove(k);
                }
                None => self.selected.push(id),
            },
            (Some(id), false) => self.selected = vec![id],
            (None, _) => self.selected.clear(),
        }
        self.synced = self.selected.clone();
    }

    /// A double-click on the row of frame `id`: if its first click selected that frame
    /// alone out of several ([`Self::click_doc`]), they are selected again, so that the
    /// double-click acts on all of them.
    pub(super) fn undo_collapse(&mut self, id: DocId) {
        if self.collapsed.contains(&id) {
            self.selected = std::mem::take(&mut self.collapsed);
            self.synced = self.selected.clone();
        }
    }
}

/// The project panel entry of the document of frame `id`.
fn panel_item_of(project: &Project, id: DocId) -> Option<PanelItem> {
    match project.find(project.frame_owner(id)?)? {
        DocRef::Sheet(b) => Some(PanelItem::Book(b)),
        DocRef::Graph(g) => Some(PanelItem::Graph(g)),
        DocRef::Note(n) => Some(PanelItem::Note(n)),
    }
}

/// Draws the relatives line `parts` ([`RelPart`]) into the status bar; a click on a name
/// pushes its action.
pub(super) fn relatives_ui(ui: &mut Ui, parts: &[RelPart], actions: &mut Vec<Action>) {
    ui.spacing_mut().item_spacing.x = 0.0;
    for part in parts {
        match part {
            RelPart::Text(t) => {
                ui.label(RichText::new(t).weak());
            }
            RelPart::Link { text, tab, cmd } => {
                let tip = match cmd {
                    Some(Cmd::GoToData) => {
                        "Select these columns in their worksheet (Ctrl/⌘-click: open it beside)."
                    }
                    _ => "Select its frame, or open it (Ctrl/⌘-click: open it beside).",
                };
                let r = ui.link(text).on_hover_text(tip);
                if r.clicked() {
                    let beside = ui.input(|i| i.modifiers.command);
                    actions.push(match (beside, cmd) {
                        (true, _) => Action::OpenBeside(*tab),
                        (false, Some(c)) => Action::Run(*c),
                        (false, None) => Action::Open(*tab),
                    });
                }
            }
        }
    }
}

impl NovaplotApp {
    /// The relatives line of the status bar (SI-02): with a worksheet in front, the graphs
    /// that plot its selected whole columns ([`column_relatives`]); else the data and
    /// relatives of the plot selected first in the active graph ([`plot_relatives`]). Empty
    /// when neither applies.
    pub(super) fn relatives_line(&self) -> Vec<RelPart> {
        if self.session.prefs.get().selection_relatives
            != novaplot_session::prefs::Relatives::Everywhere
        {
            return Vec::new();
        }
        let p = &self.session.project;
        if let Some((_, Tab::Workbook(b))) = self.front_tab() {
            let rows = p.workbooks.get(b).map_or(0, |w| w.rows());
            let cols = self
                .grids
                .get(&b)
                .map(|g| g.whole_columns(rows))
                .unwrap_or_default();
            return column_relatives(p, b, &cols);
        }
        match self.highlights.source {
            Some(first) => plot_relatives(p, first, &self.highlights.peers),
            None => Vec::new(),
        }
    }

    /// The documents related to the frames selected on this window's canvas
    /// ([`related_docs`]).
    #[cfg(test)]
    pub(super) fn related_docs(&self) -> Vec<(DocId, String)> {
        self.highlights.docs.clone()
    }

    /// Whether the entry clicked last is a document with a frame on the shown canvas: then
    /// the panel's selection of documents is the selection of frames.
    pub(super) fn panel_item_framed(&self) -> bool {
        self.panel_item
            .and_then(|c| framed_doc(&self.session.project, c, &self.current_folder))
            .is_some()
    }

    /// The project panel entries shown selected because their frames are selected on the
    /// canvas: while the entry clicked last is a document on the canvas
    /// ([`Self::panel_item_framed`]), those of all selected frames; else none (a sheet, a
    /// graph part or a document off the canvas is selected alone).
    pub(super) fn canvas_panel_items(&self) -> Vec<PanelItem> {
        if !self.panel_item_framed() {
            return Vec::new();
        }
        let project = &self.session.project;
        self.canvas
            .selected
            .iter()
            .filter_map(|&d| panel_item_of(project, d))
            .collect()
    }

    /// Makes `item` the project panel's entry clicked last (its keyboard cursor), scrolled
    /// into view.
    fn panel_cursor_to(&mut self, item: PanelItem) {
        self.panel_documents = None;
        self.panel_item = Some(item);
        self.panel_item_key = panel_item_key(&self.session.project, item).map(|key| (item, key));
        self.nav_folder = None;
        panels::explorer::request_scroll(&self.ctx);
    }

    /// A click on the canvas inspector's row of frame `id` ([`CanvasState::click_doc`]):
    /// the project panel puts its cursor on that document's entry, as on a click there.
    pub(super) fn click_doc_row(&mut self, id: DocId, toggle: bool) {
        self.canvas.click_doc(Some(id), toggle);
        if let Some(item) = panel_item_of(&self.session.project, id) {
            self.panel_cursor_to(item);
        }
    }

    /// Lets the project panel follow the selection of frames on the canvas whenever it
    /// changes there: the entry of the frame selected last becomes the entry clicked last
    /// (scrolled into view if its row is shown; a folded folder stays folded), and the other
    /// selected frames' entries are shown selected too ([`Self::canvas_panel_items`]). An
    /// empty selection deselects a document entry on the canvas. Then it computes
    /// [`CanvasState::related`] for this pass.
    pub(super) fn follow_canvas_selection(&mut self) {
        let window = &mut self.windows[self.win];
        let folder = &window.current_folder;
        let project = &self.session.project;
        window
            .canvas
            .selected
            .retain(|&id| canvas_mode::on_canvas(project, id, folder));
        if self.canvas.selected != self.canvas.synced {
            self.panel_documents = None;
            self.canvas.synced = self.canvas.selected.clone();
            let item = self
                .canvas
                .selected
                .last()
                .and_then(|&d| panel_item_of(&self.session.project, d));
            match item {
                Some(item) => self.panel_cursor_to(item),
                None if self.panel_item_framed() => self.panel_item = None,
                None => {}
            }
        }
        let prefs = self.session.prefs.get();
        let now = self.ctx.input(|i| i.time);
        if !prefs.attention_flash
            || prefs.reduced_motion
            || self.canvas.flash.is_some_and(|(id, until)| {
                now >= until
                    || !canvas_mode::on_canvas(&self.session.project, id, &self.current_folder)
            })
        {
            self.canvas.flash = None;
        }
        let hover = self.hover_linked();
        let mut highlights = highlight::HighlightState::resolve(
            &self.session,
            &self.canvas.selected,
            hover.as_deref(),
            self.presentation.is_some(),
        );
        highlights.reveal &= highlights.rows != self.highlights.rows;
        self.canvas.related.clone_from(&highlights.docs);
        self.highlights = highlights;
    }
}
