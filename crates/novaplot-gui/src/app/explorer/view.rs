//! How the explorer tree lists documents: the details shown right of the names (the optional
//! columns of WS-2b), the types shown, the sort order, and the ⋯ menu that chooses them.

use std::cmp::Ordering;

use super::*;

/// Narrowest name, about four characters and "…": the details are shown only while the name
/// keeps this width.
pub(in crate::app) const NAME_MIN: f32 = 40.0;

/// A detail of a document row (a column of the former document list), and what documents
/// are sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(in crate::app) enum ListColumn {
    /// The name.
    Name,
    /// Workbook, graph or note; sorted by it, workbooks come first.
    #[default]
    Type,
    /// Rows × columns or sheets of a workbook, number of plots of a graph.
    Size,
    /// The comment of a workbook (from its information), if it has one.
    Comment,
    /// The folder of the document (the list "All workbooks").
    Folder,
    /// The presentation order of a graph, if it has one (WS-9).
    Order,
}

/// The details the user can show right of the name, in the order of the menu.
const OPTIONAL_COLUMNS: [ListColumn; 4] = [
    ListColumn::Type,
    ListColumn::Size,
    ListColumn::Comment,
    ListColumn::Order,
];

impl ListColumn {
    /// Its name in the menu.
    pub(in crate::app) fn title(self) -> &'static str {
        match self {
            ListColumn::Name => "Name",
            ListColumn::Type => "Type",
            ListColumn::Size => "Size",
            ListColumn::Comment => "Comment",
            ListColumn::Folder => "Folder",
            ListColumn::Order => "Order",
        }
    }

    /// Id of the column in the preference
    /// [`explorer_columns`](novaplot_session::prefs::Preferences::explorer_columns).
    fn id(self) -> &'static str {
        match self {
            ListColumn::Name => "name",
            ListColumn::Type => "type",
            ListColumn::Size => "size",
            ListColumn::Comment => "comment",
            ListColumn::Folder => "folder",
            ListColumn::Order => "order",
        }
    }
}

/// The order in which a row too narrow for its details drops them: the optional ones first,
/// Size (the default detail) and Folder (the only one of "All workbooks") last.
const DROP_ORDER: [ListColumn; 5] = [
    ListColumn::Comment,
    ListColumn::Type,
    ListColumn::Order,
    ListColumn::Size,
    ListColumn::Folder,
];

/// The optional columns chosen in preference text `pref` (column ids separated by spaces).
pub(in crate::app) fn chosen_columns(pref: &str) -> Vec<ListColumn> {
    let ids: Vec<String> = pref.split_whitespace().map(str::to_lowercase).collect();
    OPTIONAL_COLUMNS
        .into_iter()
        .filter(|c| ids.iter().any(|id| id == c.id()))
        .collect()
}

/// The preference text for the optional columns `chosen`.
pub(super) fn columns_pref(chosen: &[ListColumn]) -> String {
    OPTIONAL_COLUMNS
        .iter()
        .filter(|c| chosen.contains(c))
        .map(|c| c.id())
        .collect::<Vec<_>>()
        .join(" ")
}

/// How the tree lists documents: window state kept in egui's memory, not in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) struct ListView {
    /// What documents are sorted by inside a folder (folders always come first).
    pub(in crate::app) sort: ListColumn,
    /// Sorted from Z to A (largest first).
    pub(in crate::app) descending: bool,
    /// Workbooks are listed.
    pub(in crate::app) show_books: bool,
    /// Graphs are listed.
    pub(in crate::app) show_graphs: bool,
    /// Notes are listed.
    pub(in crate::app) show_notes: bool,
    /// The sheets of workbooks and the layers and plots of graphs unfold under them.
    pub(in crate::app) show_parts: bool,
}

impl Default for ListView {
    fn default() -> Self {
        Self {
            sort: ListColumn::Type,
            descending: false,
            show_books: true,
            show_graphs: true,
            show_notes: true,
            show_parts: true,
        }
    }
}

impl ListView {
    fn id() -> Id {
        Id::new("novaplot_explorer_view")
    }

    /// The view of the tree in window `ctx`.
    pub(in crate::app) fn load(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp(Self::id())).unwrap_or_default()
    }

    pub(super) fn store(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(Self::id(), self));
    }
}

/// A document row of the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::app) enum DocRow {
    /// A workbook (index of its first sheet).
    Book(usize),
    /// A graph.
    Graph(usize),
    /// A note.
    Note(usize),
}

/// The documents listed under `folder`: those filed or linked there, or with a search `query`
/// (lower case) those in any folder whose name contains it (workbooks also by the name of a
/// sheet or column); filtered by type and sorted as `view` says, ties by name.
pub(in crate::app) fn document_rows(
    project: &Project,
    folder: &str,
    query: &str,
    view: ListView,
) -> Vec<DocRow> {
    let books = (0..project.workbooks.len())
        .filter(|_| view.show_books)
        .filter(|&i| project.workbooks[i].is_first_sheet())
        .filter(|&i| {
            if query.is_empty() {
                project.workbooks[i].doc.is_shown_in(folder)
            } else {
                book_matches(project, i, query)
            }
        })
        .map(DocRow::Book);
    let graphs = (0..project.graphs.len())
        .filter(|_| view.show_graphs)
        .filter(|&g| {
            let graph = &project.graphs[g];
            if query.is_empty() {
                graph.doc.is_shown_in(folder)
            } else {
                name_matches(&graph.name, query)
            }
        })
        .map(DocRow::Graph);
    let notes = (0..project.notes.len())
        .filter(|_| view.show_notes)
        .filter(|&n| {
            let note = &project.notes[n];
            if query.is_empty() {
                note.doc.is_shown_in(folder)
            } else {
                name_matches(&note.name, query) || name_matches(&note.text, query)
            }
        })
        .map(DocRow::Note);
    let mut rows: Vec<DocRow> = books.chain(graphs).chain(notes).collect();
    sort_rows(project, view, &mut rows);
    rows
}

/// Sorts `rows` as `view` says, ties by name.
pub(super) fn sort_rows(project: &Project, view: ListView, rows: &mut [DocRow]) {
    rows.sort_by(|&a, &b| {
        let order = compare(project, view.sort, a, b)
            .then_with(|| compare(project, ListColumn::Name, a, b));
        if view.descending {
            order.reverse()
        } else {
            order
        }
    });
}

/// Whether workbook `i` (first sheet) matches search `query` by its own name or the name of
/// one of its sheets or columns.
pub(super) fn book_matches(project: &Project, i: usize, query: &str) -> bool {
    name_matches(project.workbooks[i].book_name(), query)
        || project.sheets_of(i).iter().any(|&j| {
            let sheet = &project.workbooks[j];
            name_matches(sheet.sheet_name(), query) || !matching_columns(sheet, query).is_empty()
        })
}

fn compare(project: &Project, column: ListColumn, a: DocRow, b: DocRow) -> Ordering {
    let rank = |r: DocRow| match r {
        DocRow::Book(_) => 0,
        DocRow::Graph(_) => 1,
        DocRow::Note(_) => 2,
    };
    let size = |r: DocRow| match r {
        DocRow::Book(i) => {
            let wb = &project.workbooks[i];
            (wb.rows(), wb.columns.len())
        }
        DocRow::Graph(g) => (plot_count(&project.graphs[g]), 0),
        DocRow::Note(n) => (project.notes[n].text.lines().count(), 0),
    };
    // Graphs with a presentation order first, by it; then the others.
    let order = |r: DocRow| match r {
        DocRow::Graph(g) => project.graphs[g]
            .presentation_order
            .map_or((1, 0), |n| (0, n)),
        DocRow::Book(_) | DocRow::Note(_) => (2, 0),
    };
    match column {
        ListColumn::Type => rank(a).cmp(&rank(b)),
        ListColumn::Size => size(a).cmp(&size(b)),
        ListColumn::Order => order(a).cmp(&order(b)),
        _ => {
            let key = |r| cell_text(project, column, r).to_lowercase();
            key(a).cmp(&key(b))
        }
    }
}

/// Number of plots in graph `g`.
pub(super) fn plot_count(g: &novaplot_plot::Graph) -> usize {
    g.layers.iter().map(|l| l.plots.len()).sum()
}

/// `n` and the word `one` (singular) or `many` (plural): "1 plot", "3 plots".
pub(super) fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// The comment of workbook `wb`: the first information entry named comment, description,
/// title or long name; empty if it has none.
fn book_comment(wb: &novaplot_session::Workbook) -> &str {
    const KEYS: [&str; 5] = ["comment", "comments", "description", "title", "long name"];
    wb.metadata
        .iter()
        .find(|(k, _)| KEYS.contains(&k.trim().to_lowercase().as_str()))
        .map_or("", |(_, v)| v.as_str())
}

/// The text of `column` in row `row`.
pub(in crate::app) fn cell_text(project: &Project, column: ListColumn, row: DocRow) -> String {
    let folder = match row {
        DocRow::Book(i) => &project.workbooks[i].doc.folder,
        DocRow::Graph(g) => &project.graphs[g].doc.folder,
        DocRow::Note(n) => &project.notes[n].doc.folder,
    };
    match (column, row) {
        (ListColumn::Name, DocRow::Note(n)) => project.notes[n].name.clone(),
        (ListColumn::Type, DocRow::Note(_)) => "Note".to_owned(),
        (ListColumn::Size, DocRow::Note(n)) => {
            count(project.notes[n].text.lines().count(), "line", "lines")
        }
        (ListColumn::Comment | ListColumn::Order, DocRow::Note(_)) => String::new(),
        (ListColumn::Name, DocRow::Book(i)) => project.workbooks[i].book_name().to_owned(),
        (ListColumn::Name, DocRow::Graph(g)) => project.graphs[g].name.clone(),
        (ListColumn::Type, DocRow::Book(_)) => "Workbook".to_owned(),
        (ListColumn::Type, DocRow::Graph(_)) => "Graph".to_owned(),
        (ListColumn::Size, DocRow::Book(i)) => match project.sheets_of(i).len() {
            n if n > 1 => format!("{n} sheets"),
            _ => {
                let wb = &project.workbooks[i];
                format!("{} × {}", wb.rows(), wb.columns.len())
            }
        },
        (ListColumn::Size, DocRow::Graph(g)) => {
            count(plot_count(&project.graphs[g]), "plot", "plots")
        }
        (ListColumn::Comment, DocRow::Book(i)) => book_comment(&project.workbooks[i]).to_owned(),
        (ListColumn::Comment, DocRow::Graph(_)) => String::new(),
        (ListColumn::Folder, _) => format!("/{folder}"),
        (ListColumn::Order, DocRow::Graph(g)) => project.graphs[g]
            .presentation_order
            .map_or_else(String::new, |n| n.to_string()),
        (ListColumn::Order, DocRow::Book(_)) => String::new(),
    }
}

/// The details of a row `width` wide that fit beside a name of at least [`NAME_MIN`]:
/// `details` are the chosen ones in the order of the row, each with the width it takes
/// (its text and the spacing before it). Too narrow a row drops details in [`DROP_ORDER`]
/// until the name keeps its minimum; the rest keep their order.
pub(in crate::app) fn fit_details(width: f32, details: &[(ListColumn, f32)]) -> Vec<ListColumn> {
    let mut shown: Vec<(ListColumn, f32)> = details.to_vec();
    for c in DROP_ORDER {
        let used: f32 = shown.iter().map(|d| d.1).sum();
        if width - used >= NAME_MIN {
            break;
        }
        shown.retain(|d| d.0 != c);
    }
    let used: f32 = shown.iter().map(|d| d.1).sum();
    if width - used < NAME_MIN {
        shown.clear();
    }
    shown.into_iter().map(|d| d.0).collect()
}

/// A detail drawn in a row: its text and the width of the text.
pub(super) struct Detail {
    pub(super) text: String,
    pub(super) width: f32,
}

/// Width of `text` drawn as a detail (small), rounded up so that it is never cut.
fn text_width(ui: &Ui, text: &str) -> f32 {
    egui::WidgetText::from(RichText::new(text).small())
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size()
        .x
        .ceil()
        + 1.0
}

/// The details `texts` (each with its column, in the order of the row) that fit into a row
/// `width` wide beside the name, measured in the font they are drawn in.
pub(super) fn fit_texts(ui: &Ui, width: f32, texts: Vec<(ListColumn, String)>) -> Vec<Detail> {
    let gap = ui.spacing().item_spacing.x;
    let measured: Vec<(ListColumn, f32)> = texts
        .iter()
        .map(|(c, t)| (*c, text_width(ui, t) + gap))
        .collect();
    let shown = fit_details(width, &measured);
    texts
        .into_iter()
        .zip(measured)
        .filter(|((c, _), _)| shown.contains(c))
        .map(|((_, text), (_, w))| Detail {
            text,
            width: w - gap,
        })
        .collect()
}

/// The details of `chosen` that fit into row `row`, `width` wide beside its name; `size`
/// replaces the text of the Size detail (`from Demo` of a linked copy, `not on canvas`).
pub(super) fn row_details(
    ui: &Ui,
    project: &Project,
    chosen: &[ListColumn],
    row: DocRow,
    size: Option<&str>,
    width: f32,
) -> Vec<Detail> {
    let texts = OPTIONAL_COLUMNS
        .into_iter()
        .filter(|c| chosen.contains(c))
        .map(|c| {
            let text = match (c, size) {
                (ListColumn::Size, Some(s)) => s.to_owned(),
                _ => cell_text(project, c, row),
            };
            (c, text)
        })
        .filter(|(_, text)| !text.is_empty())
        .collect();
    fit_texts(ui, width, texts)
}

/// Width of the details `details` with the spacing before each.
pub(super) fn details_width(ui: &Ui, details: &[Detail]) -> f32 {
    details
        .iter()
        .map(|d| d.width + ui.spacing().item_spacing.x)
        .sum()
}

/// A cell `width` wide in a row of the tree; returns what `add` returned.
///
/// The cell allocates `width` in the row and clips its contents to it, so that a label or
/// button inside never requests more width than the panel has. `right`: its contents are
/// aligned to its right edge.
pub(super) fn cell<R>(ui: &mut Ui, width: f32, right: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = width.max(0.0);
    let height = ui.spacing().interact_size.y;
    let (_, rect) = ui.allocate_space(egui::vec2(width, height));
    let layout = if right {
        egui::Layout::right_to_left(egui::Align::Center)
    } else {
        egui::Layout::left_to_right(egui::Align::Center)
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child)
}

/// A detail cell: `text` weak and small at the right of a cell `width` wide.
pub(super) fn detail(ui: &mut Ui, width: f32, text: &str) {
    cell(ui, width, true, |ui| {
        ui.label(RichText::new(text).small().weak())
            .on_hover_text(text)
    });
}

/// The details `details` right of the name of a row.
pub(super) fn other_cells(ui: &mut Ui, details: &[Detail]) {
    for d in details {
        detail(ui, d.width, &d.text);
    }
}

/// The ⋯ menu of the explorer: the types shown, the details right of the names, the sort
/// order, whether the parts of documents unfold, the list "All workbooks" and Collapse all
/// folders.
pub(super) struct ListMenu<'a> {
    /// The optional columns chosen; a change is saved as preference after the panel.
    pub(super) chosen: Vec<ListColumn>,
    pub(super) view: &'a mut ListView,
    /// The list "All workbooks" is shown instead of the tree.
    pub(super) all_data: bool,
    /// Collapse all folders was chosen.
    pub(super) collapse: bool,
}

impl ListMenu<'_> {
    pub(super) fn ui(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Show").small().weak());
        let v = &mut *self.view;
        for (on, label, help) in [
            (
                &mut v.show_books,
                "Workbooks",
                "List workbooks (data with one or more sheets).",
            ),
            (
                &mut v.show_graphs,
                "Graphs",
                "List graphs (figure pages with layers and plots).",
            ),
            (&mut v.show_notes, "Notes", "List notes (text documents)."),
        ] {
            ui.checkbox(on, label).on_hover_text(help);
        }
        ui.separator();
        ui.label(RichText::new("Details").small().weak());
        for c in OPTIONAL_COLUMNS {
            let mut on = self.chosen.contains(&c);
            let help = match c {
                ListColumn::Type => "Show whether a document is a workbook, graph or note.",
                ListColumn::Size => {
                    "Show rows × columns (or sheets) of a workbook, plots of a graph."
                }
                ListColumn::Comment => "Show the comment of a workbook (from its information).",
                _ => "Show the presentation order of a graph (set in its inspector).",
            };
            if ui
                .checkbox(&mut on, c.title())
                .on_hover_text(help)
                .changed()
            {
                if on {
                    self.chosen.push(c);
                } else {
                    self.chosen.retain(|&k| k != c);
                }
            }
        }
        ui.separator();
        ui.menu_button("Sort by", |ui| {
            for c in [
                ListColumn::Type,
                ListColumn::Name,
                ListColumn::Size,
                ListColumn::Order,
            ] {
                if ui
                    .radio(self.view.sort == c, c.title())
                    .on_hover_text(format!(
                        "Sort the documents of each folder by {}; folders stay first.",
                        c.title().to_lowercase()
                    ))
                    .clicked()
                {
                    self.view.sort = c;
                    ui.close();
                }
            }
            ui.separator();
            ui.checkbox(&mut self.view.descending, "Descending")
                .on_hover_text("Sort from Z to A, largest first.");
        });
        ui.checkbox(&mut self.view.show_parts, "Show plots and sheets")
            .on_hover_text(
                "Let workbooks unfold into their sheets and graphs into their layers and plots.",
            );
        ui.separator();
        ui.checkbox(&mut self.all_data, "All workbooks")
            .on_hover_text("List every workbook of the project, whatever folder it is in, instead of the tree.");
        if ui
            .button("Collapse all folders")
            .on_hover_text("Fold every folder of the tree.")
            .clicked()
        {
            self.collapse = true;
            ui.close();
        }
    }
}
