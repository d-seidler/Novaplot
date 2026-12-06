//! Data flow across folders (WS-8c, `docs/design/data-flow.md`): the commands "Show
//! dependents" (a popup listing the graphs and result sheets that use a workbook, in any
//! folder) and "Show sources here" (references of a graph's workbooks in the folder shown);
//! on the level of plots and columns (SI-02) "Go to data" and "Show plots of this column".

use super::*;
use crate::icons::{IC_GRAPH, IC_WORKBOOK};
use novaplot_session::{DocId, DocRef, PlotRef};

/// An entry of the dependents popup: the window to open, its label and its home folder.
type Entry = (Tab, String, String);

impl NovaplotApp {
    /// Runs "Show dependents" or "Show sources here".
    pub(super) fn data_flow_command(&mut self, cmd: Cmd) -> Result<String, String> {
        let p = &self.session.project;
        let msg = match cmd {
            Cmd::ShowDependents => {
                let b = self.require_book()?;
                let wb = &p.workbooks[b];
                let n = p.dependents_of(wb.doc.id).len();
                let name = wb.book_name().to_owned();
                self.dependents = Some(wb.doc.id);
                match n {
                    0 => format!(
                        "Nothing uses workbook {name}: no graph plots it, no analysis made a sheet from it."
                    ),
                    1 => format!("1 document uses workbook {name}."),
                    n => format!("{n} documents use workbook {name}."),
                }
            }
            Cmd::ShowSourcesHere => {
                let g = self.session.active_graph.ok_or("Open a graph first.")?;
                let id = self.session.graph(g)?.doc.id;
                let folder = self.current_folder.clone();
                let msg = self.session.show_sources_in(id, &folder)?;
                self.session.place_frames(&folder);
                msg
            }
            Cmd::GoToData => self.jump(Self::go_to_data)?,
            Cmd::ShowPlotsOfColumn => self.show_plots_of_columns()?,
            _ => return Err(format!("{} is not a data flow command.", spec(cmd).id)),
        };
        self.info(msg.clone());
        Ok(msg)
    }

    /// "Go to data" (SI-02): shows the worksheet of the selected plot with the plot's columns
    /// of that sheet selected and the first of them scrolled into view.
    fn go_to_data(&mut self) -> Result<String, String> {
        let p = &self.session.project;
        let (g, layer, plot) = self
            .session
            .selected_plot()
            .ok_or("Select a plot first (click a curve).")?;
        let r = PlotRef {
            graph: p.graphs[g].doc.id,
            layer,
            plot,
        };
        let cols = p.columns_of_plot(r);
        let (sheet, _, _) = cols
            .iter()
            .find(|c| c.2 == novaplot_plot::PlotRole::Y)
            .or(cols.first())
            .ok_or("The selected plot reads no worksheet columns.")?;
        let Some(DocRef::Sheet(b)) = p.find(*sheet) else {
            return Err("The worksheet of the selected plot is missing.".into());
        };
        let wb = &p.workbooks[b];
        let mut names: Vec<String> = Vec::new();
        let mut idx: Vec<usize> = Vec::new();
        for (s, name, _) in &cols {
            if s == sheet
                && let Some(i) = wb.columns.iter().position(|c| c.meta.short_name == *name)
                && !idx.contains(&i)
            {
                idx.push(i);
                names.push(name.clone());
            }
        }
        let (rows, sheet_name) = (wb.rows(), wb.name.clone());
        self.switch_sheet(b, b);
        let grid = self.windows[self.win].grids.entry(b).or_default();
        if let Some(&first) = idx.iter().min() {
            grid.go_to(first, 0);
        }
        grid.select_column_set(&idx, rows);
        Ok(format!(
            "Columns {} of {sheet_name}, the data of the selected plot.",
            names.join(", ")
        ))
    }

    /// "Show plots of this column" (SI-02): selects the frames of the graphs that plot the
    /// columns selected in the active worksheet, on the canvas shown; if none of them has a
    /// frame there, opens the first.
    fn show_plots_of_columns(&mut self) -> Result<String, String> {
        let b = self.require_book()?;
        let cols = self.selected_columns(b);
        let p = &self.session.project;
        let wb = &p.workbooks[b];
        let names: Vec<&str> = cols
            .iter()
            .filter_map(|&c| Some(wb.columns.get(c)?.meta.short_name.as_str()))
            .collect();
        if names.is_empty() {
            return Err("Select one or more columns first (click a column header).".into());
        }
        let mut graphs: Vec<DocId> = Vec::new();
        for r in p.plots_using(wb.doc.id, &names) {
            if !graphs.contains(&r.graph) {
                graphs.push(r.graph);
            }
        }
        let cols = names.join(", ");
        if graphs.is_empty() {
            return Ok(format!("No graph plots column {cols}."));
        }
        let what = format!("Column {cols}");
        let name = |id: DocId| p.graph(id).map_or("?", |g| g.name.as_str()).to_owned();
        let all: Vec<String> = graphs.iter().map(|&g| name(g)).collect();
        let folder = self.current_folder.clone();
        let framed: Vec<DocId> = graphs
            .iter()
            .filter_map(|&g| p.frame_owner(g))
            .filter(|&g| super::canvas_mode::on_canvas(p, g, &folder))
            .collect();
        if framed.is_empty() {
            let Some(DocRef::Graph(i)) = p.find(graphs[0]) else {
                return Err("The graph is missing.".into());
            };
            self.open(Tab::Graph(i));
            return Ok(format!(
                "{what} is plotted in {}; opened {}.",
                all.join(", "),
                all[0]
            ));
        }
        self.canvas.selected = framed;
        Ok(format!(
            "{what} is plotted in {}; their frames here are selected.",
            all.join(", ")
        ))
    }

    /// The entries of the dependents popup for workbook `id`.
    fn dependent_entries(&self, id: DocId) -> Vec<Entry> {
        let p = &self.session.project;
        p.dependents_of(id)
            .into_iter()
            .filter_map(|d| {
                let (tab, label) = match p.find(d)? {
                    DocRef::Graph(i) => (Tab::Graph(i), format!("{IC_GRAPH} {}", p.graphs[i].name)),
                    DocRef::Sheet(i) => (
                        Tab::Workbook(i),
                        format!("{IC_WORKBOOK} {}", p.workbooks[i].name),
                    ),
                    DocRef::Note(_) => return None,
                };
                Some((
                    tab,
                    label,
                    format!("/{}", p.folder_of(d).unwrap_or_default()),
                ))
            })
            .collect()
    }

    /// The "Show dependents" popup while it is open: one row per dependent with its folder; a
    /// click opens it in its home folder and closes the popup.
    pub(super) fn dependents_ui(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let Some(id) = self.dependents else { return };
        let Some(book) = self
            .session
            .project
            .sheet(id)
            .map(|w| w.book_name().to_owned())
        else {
            self.dependents = None;
            return;
        };
        let entries = self.dependent_entries(id);
        let mut open = true;
        let mut chosen = None;
        egui::Window::new(format!("Used by {book}"))
            .id(Id::new("dependents_popup"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(ctx.content_rect().center() - egui::vec2(160.0, 120.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Graphs and result sheets that use it, in every folder.")
                        .small()
                        .weak(),
                );
                if entries.is_empty() {
                    ui.label("Nothing uses this workbook.");
                }
                egui::Grid::new("dependents_grid")
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (tab, label, folder) in &entries {
                            if ui
                                .selectable_label(false, label)
                                .on_hover_text("Open it in its folder.")
                                .clicked()
                            {
                                chosen = Some(*tab);
                            }
                            ui.label(RichText::new(folder).small().weak());
                            ui.end_row();
                        }
                    });
            });
        if let Some(tab) = chosen {
            actions.push(Action::Open(tab));
            open = false;
        }
        if !open {
            self.dependents = None;
        }
    }
}
