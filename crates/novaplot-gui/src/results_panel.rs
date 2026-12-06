//! The results panel (QOL-44): the outcome of the last analysis, docked beside the document
//! (View › Results), so its report can be read without leaving the graph. It shows the
//! message, the warnings and each result sheet as a collapsible table (numbers as the column
//! shows them, else with 6 significant digits), with Copy as table (tab-separated) and a link
//! that opens the sheet. The window keeps the last outcome; nothing here is saved.

use egui::{RichText, Ui};
use novaplot_core::DocId;
use novaplot_data::{Column, ColumnDisplay, Notation};
use novaplot_session::operations::OpOutcome;
use novaplot_session::{Session, Workbook};

/// Rows of a table drawn in the panel; longer tables end with a note (Copy takes all rows).
const MAX_ROWS: usize = 200;

/// The last analysis result as the panel shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LastResult {
    /// Name of the analysis (the operation's label).
    pub title: String,
    /// What was done.
    pub message: String,
    /// Things worth noticing.
    pub warnings: Vec<String>,
    /// The result sheets (tables), by id, so undo or deleting a sheet drops it from the panel.
    pub sheets: Vec<DocId>,
}

impl LastResult {
    /// The result `out` of analysis `title` in `s`.
    pub fn from_outcome(s: &Session, title: &str, out: &OpOutcome) -> Self {
        Self {
            title: title.to_owned(),
            message: out.message.clone(),
            warnings: out.warnings.clone(),
            sheets: out
                .sheets
                .iter()
                .filter_map(|&i| s.project.workbooks.get(i).map(|w| w.doc.id))
                .collect(),
        }
    }
}

/// What the user did in the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultsEvent {
    /// Open the sheet with this index.
    OpenSheet(usize),
    /// A table was copied (its sheet name).
    Copied(String),
}

/// The results panel and the last outcome.
#[derive(Debug, Default)]
pub struct ResultsPanel {
    /// Whether it is shown.
    pub open: bool,
    /// The last analysis result.
    pub last: Option<LastResult>,
}

impl ResultsPanel {
    /// Keeps `last` as the result shown; the panel opens when the result has tables.
    pub fn set(&mut self, last: LastResult) {
        if !last.sheets.is_empty() {
            self.open = true;
        }
        self.last = Some(last);
    }

    /// Draws the panel. Returns what the user did; `open` turns false when it is closed.
    pub fn show(&mut self, ui: &mut Ui, s: &Session) -> Option<ResultsEvent> {
        let mut event = None;
        ui.horizontal(|ui| {
            ui.heading("Results");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(crate::icons::IC_ERROR)
                    .on_hover_text("Close the results panel (View › Results).")
                    .clicked()
                {
                    self.open = false;
                }
            });
        });
        let Some(last) = &self.last else {
            ui.label(
                RichText::new(
                    "Run an analysis (Smooth, Find peaks, Statistics, …) to see its result here.",
                )
                .weak(),
            );
            return None;
        };
        ui.label(RichText::new(&last.title).strong());
        ui.label(&last.message);
        for w in &last.warnings {
            ui.label(RichText::new(w).color(ui.visuals().warn_fg_color));
        }
        for &id in &last.sheets {
            let Some(i) = s.project.sheet_pos(id) else {
                continue;
            };
            let wb = &s.project.workbooks[i];
            ui.separator();
            egui::CollapsingHeader::new(RichText::new(wb.sheet_name()).strong())
                .id_salt(("result_table", id))
                .default_open(true)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .button("Copy as table")
                            .on_hover_text("Copy the table as tab-separated text (all rows, numbers as shown) to paste it into a spreadsheet or text.")
                            .clicked()
                        {
                            ui.ctx().copy_text(table_tsv(wb));
                            event = Some(ResultsEvent::Copied(wb.name.clone()));
                        }
                        if ui
                            .link(format!("Open {}", wb.name))
                            .on_hover_text("Open the report sheet in its tab.")
                            .clicked()
                        {
                            event = Some(ResultsEvent::OpenSheet(i));
                        }
                    });
                    table(ui, wb);
                });
        }
        event
    }
}

/// How the panel writes the numbers of `col`: as the column shows them if its display was
/// set, else with 6 significant digits.
fn display_of(col: &Column) -> ColumnDisplay {
    if col.meta.display.is_default() {
        ColumnDisplay {
            notation: Notation::Auto,
            digits: 6,
            ..ColumnDisplay::default()
        }
    } else {
        col.meta.display.clone()
    }
}

/// The header (display names) and the rows of `wb` as text.
fn cells(wb: &Workbook) -> (Vec<String>, Vec<Vec<String>>) {
    let header = wb
        .columns
        .iter()
        .map(|c| c.meta.display_name().to_owned())
        .collect();
    let displays: Vec<ColumnDisplay> = wb.columns.iter().map(display_of).collect();
    let rows = (0..wb.rows())
        .map(|r| {
            wb.columns
                .iter()
                .zip(&displays)
                .map(|(c, d)| c.get(r).map(|v| d.format_value(&v)).unwrap_or_default())
                .collect()
        })
        .collect();
    (header, rows)
}

/// Sheet `wb` as tab-separated text: a header line of display names, then one line per row
/// with the numbers as the panel shows them.
pub fn table_tsv(wb: &Workbook) -> String {
    let (header, rows) = cells(wb);
    let mut out = header.join("\t");
    out.push('\n');
    for row in rows {
        out.push_str(&row.join("\t"));
        out.push('\n');
    }
    out
}

/// Draws `wb` as a table (at most [`MAX_ROWS`] rows), numbers right-aligned.
fn table(ui: &mut Ui, wb: &Workbook) {
    let (header, rows) = cells(wb);
    egui::ScrollArea::horizontal()
        .id_salt(("result_scroll", wb.doc.id))
        .show(ui, |ui| {
            egui::Grid::new(("result_grid", wb.doc.id))
                .striped(true)
                .spacing([10.0, 3.0])
                .show(ui, |ui| {
                    for h in &header {
                        ui.label(RichText::new(h).strong());
                    }
                    ui.end_row();
                    for row in rows.iter().take(MAX_ROWS) {
                        for cell in row {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(cell);
                                },
                            );
                        }
                        ui.end_row();
                    }
                });
        });
    if rows.len() > MAX_ROWS {
        ui.label(
            RichText::new(format!(
                "{} more rows: open the sheet, or Copy as table for all of them.",
                rows.len() - MAX_ROWS
            ))
            .weak(),
        );
    }
}
