//! The search of the explorer: the tree keeps its shape and shows only the matches and the
//! folders and documents that hold them, all unfolded. Matches are document names, note
//! texts, sheet and column names, plot names and folder names (a matching folder shows with
//! all its documents).

use std::collections::{HashMap, HashSet};

use super::*;

/// What the tree shows for a search: every set holds the entries that match or contain a
/// match.
#[derive(Debug, Clone, Default, PartialEq)]
pub(in crate::app) struct SearchHits {
    /// Folders shown (`""`: the project), with the ancestors of every match.
    pub(in crate::app) folders: HashSet<String>,
    /// Folders whose name matches: all their documents are shown.
    pub(in crate::app) full: HashSet<String>,
    /// Workbooks shown (index of the first sheet).
    pub(in crate::app) books: HashSet<usize>,
    /// Sheets shown, with the indices of their matching columns.
    pub(in crate::app) sheets: HashMap<usize, Vec<usize>>,
    /// Graphs shown.
    pub(in crate::app) graphs: HashSet<usize>,
    /// Plots shown: (graph, layer, plot).
    pub(in crate::app) plots: HashSet<(usize, usize, usize)>,
    /// Notes shown.
    pub(in crate::app) notes: HashSet<usize>,
    /// Number of matching entries.
    pub(in crate::app) results: usize,
    /// Folders that hold a matching entry (the home folder of a matching document).
    pub(in crate::app) result_folders: HashSet<String>,
}

/// `folder` and the folders above it, up to the project (`""`).
pub(super) fn ancestors(folder: &str) -> impl Iterator<Item = &str> {
    let mut next = Some(folder);
    std::iter::from_fn(move || {
        let f = next?;
        next = (!f.is_empty()).then(|| parent_of(f));
        Some(f)
    })
}

impl SearchHits {
    /// Whether document `row` is shown under `folder` (in which it is filed or linked).
    pub(in crate::app) fn shows(&self, row: DocRow) -> bool {
        match row {
            DocRow::Book(i) => self.books.contains(&i),
            DocRow::Graph(g) => self.graphs.contains(&g),
            DocRow::Note(n) => self.notes.contains(&n),
        }
    }

    fn hit(&mut self, home: &str) {
        self.results += 1;
        self.result_folders.insert(home.to_owned());
    }
}

/// The entries of `project` the tree shows for search `query` (lower case, not empty).
pub(in crate::app) fn tree_hits(project: &Project, query: &str) -> SearchHits {
    let mut h = SearchHits::default();
    let folders = project.folders();
    for f in &folders {
        if name_matches(leaf_name(f), query) {
            h.full.insert(f.clone());
            h.hit(f);
        }
    }
    let mut docs: Vec<&novaplot_session::DocInfo> = Vec::new();
    for i in (0..project.workbooks.len()).filter(|&i| project.workbooks[i].is_first_sheet()) {
        let wb = &project.workbooks[i];
        let book_hit = name_matches(wb.book_name(), query);
        if book_hit {
            h.hit(&wb.doc.folder);
        }
        for j in project.sheets_of(i) {
            let sheet = &project.workbooks[j];
            let cols = matching_columns(sheet, query);
            let sheet_hit = name_matches(sheet.sheet_name(), query);
            for _ in 0..cols.len() + usize::from(sheet_hit) {
                h.hit(&wb.doc.folder);
            }
            if book_hit || sheet_hit || !cols.is_empty() {
                h.sheets.insert(j, cols);
                h.books.insert(i);
            }
        }
        if h.books.contains(&i) {
            docs.push(&wb.doc);
        }
    }
    for (g, graph) in project.graphs.iter().enumerate() {
        let graph_hit = name_matches(&graph.name, query);
        if graph_hit {
            h.hit(&graph.doc.folder);
        }
        let names = crate::graph_view::ObjectNames::new(graph, project);
        for (li, l) in graph.layers.iter().enumerate() {
            for pi in 0..l.plots.len() {
                let path =
                    novaplot_core::props::ObjectPath::parse(&format!("layer:{li}/plot:{pi}"));
                let plot_hit = name_matches(&names.label(&path), query);
                if plot_hit {
                    h.hit(&graph.doc.folder);
                }
                if graph_hit || plot_hit {
                    h.plots.insert((g, li, pi));
                    h.graphs.insert(g);
                }
            }
        }
        if graph_hit {
            h.graphs.insert(g);
        }
        if h.graphs.contains(&g) {
            docs.push(&graph.doc);
        }
    }
    for (n, note) in project.notes.iter().enumerate() {
        if name_matches(&note.name, query) || name_matches(&note.text, query) {
            h.hit(&note.doc.folder);
            h.notes.insert(n);
            docs.push(&note.doc);
        }
    }
    // The folders of the matches: every folder a document is shown in, the matching folders,
    // and the folders above them.
    let all: Vec<&str> = std::iter::once("")
        .chain(folders.iter().map(String::as_str))
        .collect();
    let mut shown: Vec<&str> = h.full.iter().map(String::as_str).collect();
    for doc in docs {
        shown.extend(all.iter().copied().filter(|f| doc.is_shown_in(f)));
    }
    let shown: HashSet<String> = shown
        .into_iter()
        .flat_map(ancestors)
        .map(str::to_owned)
        .collect();
    h.folders = shown;
    // Documents of a matching folder are shown with it.
    if !h.full.is_empty() {
        let in_full = |doc: &novaplot_session::DocInfo| h.full.iter().any(|f| doc.is_shown_in(f));
        let books: Vec<usize> = (0..project.workbooks.len())
            .filter(|&i| {
                project.workbooks[i].is_first_sheet() && in_full(&project.workbooks[i].doc)
            })
            .collect();
        let graphs: Vec<usize> = (0..project.graphs.len())
            .filter(|&g| in_full(&project.graphs[g].doc))
            .collect();
        let notes: Vec<usize> = (0..project.notes.len())
            .filter(|&n| in_full(&project.notes[n].doc))
            .collect();
        h.books.extend(books);
        h.graphs.extend(graphs);
        h.notes.extend(notes);
    }
    h
}

/// How the text of a row is drawn.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Look {
    /// Small text (parts of documents).
    pub(super) small: bool,
    /// Weak and italic (a document not on the canvas).
    pub(super) off: bool,
    /// Weak and struck out (a plot whose workbook is missing).
    pub(super) missing: bool,
    /// Strong (the canvas folder).
    pub(super) strong: bool,
}

impl Look {
    /// `text` drawn this way.
    pub(super) fn rich(self, text: &str) -> RichText {
        let mut r = RichText::new(text);
        if self.small {
            r = r.small();
        }
        if self.strong {
            r = r.strong();
        }
        if self.off {
            r = canvas_mode::dimmed(r, true);
        }
        if self.missing {
            r = r.weak().strikethrough();
        }
        r
    }
}

/// `text` drawn as `look` says, with every part that matches `query` (lower case) strong.
pub(super) fn marked(ui: &Ui, text: &str, query: &str, look: Look) -> egui::WidgetText {
    let lower = text.to_lowercase();
    // Only mark when lower-casing kept the byte positions (ASCII and most scripts).
    if query.is_empty() || lower.len() != text.len() || !lower.contains(query) {
        return look.rich(text).into();
    }
    let style = ui.style();
    let mut job = egui::text::LayoutJob::default();
    let mut at = 0;
    let mut add = |part: &str, strong: bool| {
        let rich = Look {
            strong: look.strong || strong,
            ..look
        }
        .rich(part);
        rich.append_to(
            &mut job,
            style,
            egui::FontSelection::Default,
            egui::Align::Center,
        );
    };
    while let Some(k) = lower[at..].find(query) {
        let start = at + k;
        if start > at {
            add(&text[at..start], false);
        }
        add(&text[start..start + query.len()], true);
        at = start + query.len();
    }
    if at < text.len() {
        add(&text[at..], false);
    }
    job.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> Project {
        let mut s = novaplot_session::Session::new(Project::demo());
        s.new_folder("", "Figures").unwrap();
        let id = s.project.graphs[0].doc.id;
        s.set_folder(id, "Figures").unwrap();
        s.project
    }

    /// A plot name matches: its graph and the folder of the graph (with the project above
    /// it) are shown; the workbook is not.
    #[test]
    fn a_plot_match_shows_its_graph_and_folders() {
        let p = demo();
        let plot = p.graphs[0].layers[0].plots[0]
            .display_name(&p)
            .to_lowercase();
        let h = tree_hits(&p, &plot);
        assert!(h.graphs.contains(&0));
        assert!(h.plots.contains(&(0, 0, 0)));
        assert!(h.folders.contains("Figures") && h.folders.contains(""));
        assert!(h.results >= 1);
        assert!(h.result_folders.contains("Figures"));
    }

    /// A folder name matches: the folder with all its documents.
    #[test]
    fn a_folder_match_shows_all_its_documents() {
        let p = demo();
        let h = tree_hits(&p, "figu");
        assert!(h.full.contains("Figures"));
        assert!(h.graphs.contains(&0));
        assert!(h.books.is_empty(), "the workbook is at the top level");
    }

    /// A column name: its workbook and sheet with the column; nothing else.
    #[test]
    fn a_column_match_shows_its_sheet() {
        let p = demo();
        let col = p.workbooks[0].columns[1].meta.short_name.to_lowercase();
        let h = tree_hits(&p, &col);
        assert!(h.books.contains(&0));
        assert!(h.sheets.get(&0).is_some_and(|c| !c.is_empty()));
        assert_eq!(ancestors("a/b").collect::<Vec<_>>(), ["a/b", "a", ""]);
        let none = tree_hits(&p, "no such thing");
        assert_eq!(none.results, 0);
        assert!(none.folders.is_empty());
    }
}
