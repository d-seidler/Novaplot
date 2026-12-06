//! Linked hover across views (SI-01): resting the pointer on a plot (its curve, symbols or
//! legend entry, or its row in the explorer) or on a column (its worksheet header or its row
//! in the explorer) can tint worksheet headers and related project panel entries after a delay.
//!
//! This is view state only ([`HoverLink`] in each window): it is never saved, never an undo
//! step and nothing scrolls, opens or is selected. Off with the preference `link_hover`.

use super::*;
use novaplot_session::{DocId, PlotRef};
use std::rc::Rc;

/// What the pointer rests on: a plot or columns of a sheet. Columns are named as the plots
/// name them, so a frame in flight is not confused by a rename.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LinkKey {
    /// Plot `plot` of layer `layer` of graph `graph`.
    Plot {
        /// The graph.
        graph: DocId,
        /// Layer index.
        layer: usize,
        /// Plot index in the layer.
        plot: usize,
    },
    /// Columns `cols` (short names) of sheet `sheet`.
    Columns {
        /// The sheet.
        sheet: DocId,
        /// Short names of the columns.
        cols: Vec<String>,
    },
}

/// What belongs to a [`LinkKey`], as the views tint it ([`linked`]).
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Linked {
    /// The plots that read one of the linked columns, except the hovered plot itself.
    pub(super) plots: Vec<PlotRef>,
    /// The linked columns: those the hovered plot reads, or the hovered columns.
    pub(super) columns: Vec<(DocId, String)>,
    /// Documents to tint in the explorer: the source sheet of a hovered plot, the result
    /// sheets made from the columns and the graphs (other than the hovered plot's) that use
    /// them.
    pub(super) docs: Vec<DocId>,
    /// Every graph that plots one of the linked columns, the hovered plot's included.
    pub(super) graphs: Vec<DocId>,
}

#[cfg(test)]
impl Linked {
    /// Whether column `name` of sheet `sheet` is linked.
    pub(super) fn has_column(&self, sheet: DocId, name: &str) -> bool {
        self.columns.iter().any(|(s, c)| *s == sheet && c == name)
    }
}

fn push_unique<T: PartialEq>(v: &mut Vec<T>, x: T) {
    if !v.contains(&x) {
        v.push(x);
    }
}

/// What belongs to `key` in `project` (see [`Linked`]).
pub(super) fn linked(project: &Project, key: &LinkKey) -> Linked {
    let (source, groups) = match key {
        LinkKey::Plot { graph, layer, plot } => {
            let r = PlotRef {
                graph: *graph,
                layer: *layer,
                plot: *plot,
            };
            let mut groups: Vec<(DocId, Vec<String>)> = Vec::new();
            for (sheet, col, _) in project.columns_of_plot(r) {
                match groups.iter_mut().find(|(s, _)| *s == sheet) {
                    Some((_, cols)) => push_unique(cols, col),
                    None => groups.push((sheet, vec![col])),
                }
            }
            (Some(r), groups)
        }
        LinkKey::Columns { sheet, cols } => (None, vec![(*sheet, cols.clone())]),
    };
    let mut out = Linked::default();
    for (sheet, cols) in &groups {
        let names: Vec<&str> = cols.iter().map(String::as_str).collect();
        out.columns.extend(cols.iter().map(|c| (*sheet, c.clone())));
        if source.is_some() {
            push_unique(&mut out.docs, *sheet);
        }
        for p in project.plots_using(*sheet, &names) {
            push_unique(&mut out.graphs, p.graph);
            if Some(p) != source {
                push_unique(&mut out.plots, p);
            }
        }
        for d in project.results_from(*sheet, &names) {
            push_unique(&mut out.docs, d);
        }
    }
    for p in &out.plots {
        if source.is_none_or(|s| s.graph != p.graph) {
            push_unique(&mut out.docs, p.graph);
        }
    }
    out
}

/// The linked hover of one window: the source offered in the running pass, the one waiting
/// for the configured delay and the one shown, with what belongs to it cached per project revision.
#[derive(Debug, Default)]
pub(super) struct HoverLink {
    /// The first source under the pointer in the running pass.
    seen: Option<LinkKey>,
    /// A source the pointer rests on since the given time, not shown yet.
    pending: Option<(LinkKey, f64)>,
    /// The source whose relatives are shown.
    pub(super) link: Option<LinkKey>,
    /// [`linked`] of `link` at a project revision.
    cache: Option<(u64, LinkKey, Rc<Linked>)>,
}

impl HoverLink {
    /// A view reports that the pointer is on `key` in this pass (the first report wins).
    pub(super) fn offer(&mut self, key: LinkKey) {
        self.seen.get_or_insert(key);
    }

    /// Ends the pass at time `now` (seconds): a source the pointer rested on for
    /// the delay is shown, none (or `on` false) ends the link at once. Returns the
    /// seconds until a waiting source is due, for a repaint.
    pub(super) fn end_pass(&mut self, now: f64, on: bool, delay: f64) -> Option<f64> {
        let Some(seen) = self.seen.take().filter(|_| on) else {
            self.pending = None;
            self.link = None;
            return None;
        };
        if delay == 0.0 {
            self.link = Some(seen);
            self.pending = None;
            return None;
        }
        if self.link.as_ref() == Some(&seen) {
            return None;
        }
        self.link = None;
        match &self.pending {
            Some((k, since)) if *k == seen => {
                let left = since + delay - now;
                if left <= 0.0 {
                    self.link = Some(seen);
                    self.pending = None;
                    None
                } else {
                    Some(left)
                }
            }
            _ => {
                self.pending = Some((seen, now));
                Some(delay)
            }
        }
    }

    /// What belongs to the shown source, at project `revision` (cached).
    fn linked(&mut self, project: &Project, revision: u64) -> Option<Rc<Linked>> {
        let key = self.link.as_ref()?;
        match &self.cache {
            Some((rev, k, l)) if *rev == revision && k == key => Some(l.clone()),
            _ => {
                let l = Rc::new(linked(project, key));
                self.cache = Some((revision, key.clone(), l.clone()));
                Some(l)
            }
        }
    }
}

impl NovaplotApp {
    /// What belongs to the source the pointer rests on in any window of the project (the
    /// pointer is in one window at a time), if linked hover is on.
    pub(super) fn hover_linked(&mut self) -> Option<Rc<Linked>> {
        if !self.session.prefs.get().link_hover {
            return None;
        }
        let revision = self.session.revision();
        let project = &self.session.project;
        self.windows
            .iter_mut()
            .find_map(|w| w.hover.linked(project, revision))
    }

    /// Ends the linked hover of this window's pass ([`HoverLink::end_pass`]).
    pub(super) fn end_hover_pass(&mut self, ctx: &egui::Context) {
        let prefs = self.session.prefs.get();
        let on = prefs.link_hover && self.presentation.is_none();
        let delay = prefs.hover_delay_ms.clamp(0, 2000) as f64 / 1000.0;
        let now = ctx.input(|i| i.time);
        let before = self.hover.link.clone();
        if let Some(left) = self.hover.end_pass(now, on, delay) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left.max(0.0)));
        }
        if self.hover.link != before {
            ctx.request_repaint();
        }
    }
}

/// The source for plot `plot` of layer `layer` of graph `g` (index).
pub(super) fn plot_key(project: &Project, g: usize, layer: usize, plot: usize) -> Option<LinkKey> {
    Some(LinkKey::Plot {
        graph: project.graphs.get(g)?.doc.id,
        layer,
        plot,
    })
}

/// The source for column `col` (index) of sheet `book` (index).
pub(super) fn column_key(project: &Project, book: usize, col: usize) -> Option<LinkKey> {
    let wb = project.workbooks.get(book)?;
    Some(LinkKey::Columns {
        sheet: wb.doc.id,
        cols: vec![wb.columns.get(col)?.meta.short_name.clone()],
    })
}

/// The tooltip line of an explorer row for source `key`: in how many graphs its data are
/// used ("used in 3 graphs"), for the frames that are not visible.
pub(super) fn used_in_line(project: &Project, key: &LinkKey) -> String {
    match linked(project, key).graphs.len() {
        0 => "Not plotted.".to_owned(),
        1 => "Its data are used in 1 graph.".to_owned(),
        n => format!("Its data are used in {n} graphs."),
    }
}
