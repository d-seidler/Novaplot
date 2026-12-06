//! The list mode "All workbooks" of the explorer (WS-8c, `docs/design/data-flow.md`): a view,
//! not a folder, that lists every workbook of the project with the folder it is filed in. A
//! click on a workbook opens it in its home folder.

use super::view::cell;
use super::*;

/// The workbooks "All workbooks" lists (index of each first sheet): all of them, or with a
/// search `query` (lower case) those that match it; by folder, then by name.
pub(super) fn all_data_rows(project: &Project, query: &str) -> Vec<usize> {
    let mut rows: Vec<usize> = (0..project.workbooks.len())
        .filter(|&i| project.workbooks[i].is_first_sheet())
        .filter(|&i| query.is_empty() || view::book_matches(project, i, query))
        .collect();
    rows.sort_by_cached_key(|&i| {
        let wb = &project.workbooks[i];
        (wb.doc.folder.to_lowercase(), wb.book_name().to_lowercase())
    });
    rows
}

impl NovaplotApp {
    /// The list "All workbooks": every workbook with its folder; a click opens one in its
    /// home folder (which ends the list).
    pub(super) fn all_data_list(&mut self, ui: &mut Ui, query: &str, actions: &mut Vec<Action>) {
        let p = &self.session.project;
        for i in all_data_rows(p, query) {
            ui.horizontal(|ui| {
                ui.add_space(ui.spacing().indent);
                let folder = cell_text(p, ListColumn::Folder, DocRow::Book(i));
                let details =
                    view::fit_texts(ui, ui.available_width(), vec![(ListColumn::Folder, folder)]);
                let width = (ui.available_width() - view::details_width(ui, &details)).max(0.0);
                let wb = &p.workbooks[i];
                let r = cell(ui, width, false, |ui| {
                    ui.selectable_label(false, format!("{IC_WORKBOOK} {}", wb.book_name()))
                })
                .on_hover_text(format!(
                    "Workbook: {}\nIn /{}. Click to open it in its folder.",
                    wb.book_name(),
                    wb.doc.folder
                ));
                view::other_cells(ui, &details);
                if r.clicked() {
                    actions.push(Action::Open(Tab::Workbook(i)));
                }
            });
        }
    }
}
