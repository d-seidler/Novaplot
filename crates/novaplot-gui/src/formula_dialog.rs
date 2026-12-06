//! "Set column values" dialog: edit a column formula with autocompletion, a live preview of
//! the first rows, the error position marked in the formula, and the function list.

use egui::text::CCursor;
use egui::{Id, RichText, Ui};

use novaplot_session::{Project, evaluate_formula};

use crate::dialog_keys::{DialogKeys, first_field, multiline};
use crate::workbook_view::formula_assist::{FormulaAssist, project_context};

/// Rows shown in the preview.
const PREVIEW_ROWS: usize = 5;

/// Id of the formula field.
fn edit_id() -> Id {
    Id::new("formula_dialog_text")
}

/// State of the dialog.
#[derive(Debug, Default)]
pub struct FormulaDialog {
    /// Whether the dialog is shown.
    pub open: bool,
    book: usize,
    /// Name of workbook `book`, to follow it when workbooks before it are deleted or moved.
    book_name: String,
    column: String,
    text: String,
    filter: String,
    /// The last preview, with what it was computed from: evaluating a formula on a large
    /// sheet is slow, so it is redone only when the formula, the target or the project changes.
    cache: Option<(PreviewKey, Result<Preview, String>)>,
    /// Number of formula evaluations (for tests).
    evaluations: usize,
    /// Autocompletion popup of the formula field.
    assist: FormulaAssist,
    /// Byte offset in `text` where the shown error points, if any.
    error_at: Option<usize>,
}

/// What a preview depends on: formula, workbook, column and project revision.
type PreviewKey = (String, usize, String, u64);

/// The first rows of an evaluated formula.
#[derive(Debug, Clone, PartialEq)]
struct Preview {
    /// The first [`PREVIEW_ROWS`] values as text.
    shown: Vec<String>,
    /// Number of rows of the result.
    rows: usize,
}

/// What the user decided.
#[derive(Debug, Clone, PartialEq)]
pub enum FormulaEvent {
    /// Set (`Some`) or remove (`None`) the formula of `column` in workbook `book`.
    Apply {
        /// Workbook index.
        book: usize,
        /// Column short name.
        column: String,
        /// The new formula.
        formula: Option<String>,
    },
}

impl FormulaDialog {
    /// Opens the dialog for `column` of workbook `book`, starting from its current formula.
    pub fn open(&mut self, project: &Project, book: usize, column: &str) {
        self.book = book;
        self.book_name = project
            .workbooks
            .get(book)
            .map(|w| w.name.clone())
            .unwrap_or_default();
        self.column = column.to_owned();
        self.text = current_formula(project, book, column);
        self.open = true;
    }

    /// The formula being edited (for tests).
    #[cfg(test)]
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Byte offset in the formula where the shown error points (for tests).
    #[cfg(test)]
    pub(crate) fn error_at(&self) -> Option<usize> {
        self.error_at
    }

    /// Follows the dialog's workbook when one before it was deleted or moved. `false` if it
    /// is gone.
    fn follow_book(&mut self, project: &Project) -> bool {
        if project.workbooks.get(self.book).map(|w| &w.name) == Some(&self.book_name) {
            return true;
        }
        match project
            .workbooks
            .iter()
            .position(|w| w.name == self.book_name)
        {
            Some(b) => {
                self.book = b;
                true
            }
            None => false,
        }
    }

    /// The preview of `formula` (non-empty, trimmed), evaluated again only if the formula,
    /// the target column or the project `revision` changed since the last call.
    fn preview(
        &mut self,
        project: &Project,
        revision: u64,
        formula: &str,
    ) -> &Result<Preview, String> {
        let key = (formula.to_owned(), self.book, self.column.clone(), revision);
        if self.cache.as_ref().is_none_or(|(k, _)| *k != key) {
            self.evaluations += 1;
            let result =
                evaluate_formula(project, self.book, &self.column, formula).map(|col| Preview {
                    shown: (0..col.len().min(PREVIEW_ROWS))
                        .map(|i| {
                            col.get(i)
                                .map(|v| crate::workbook_view::cell_text(&v))
                                .unwrap_or_default()
                        })
                        .collect(),
                    rows: col.len(),
                });
            self.cache = Some((key, result));
        }
        &self.cache.as_ref().expect("just filled").1
    }

    /// Shows the dialog if it is open. `revision` is the project's change counter
    /// ([`Session::revision`](novaplot_session::Session::revision)).
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        project: &Project,
        revision: u64,
    ) -> Option<FormulaEvent> {
        if !self.open {
            return None;
        }
        if !self.follow_book(project) {
            self.open = false;
            return None;
        }
        let Some(wb) = project.workbooks.get(self.book) else {
            self.open = false;
            return None;
        };
        let mut event = None;
        let completion = project_context(project, self.book);
        let modal = egui::Modal::new(Id::new("formula_dialog")).show(ctx, |ui| {
            // The completion list takes Tab, Enter and Esc before the dialog does.
            self.assist
                .keys(ui.ctx(), edit_id(), &mut self.text, 0, &completion);
            let keys = DialogKeys::modal(ui);
            ui.set_width(640.0);
            ui.heading(format!("Set column values · {}", wb.name));
            ui.horizontal(|ui| {
                ui.label("Column");
                let before = self.column.clone();
                egui::ComboBox::from_id_salt("formula_column")
                    .selected_text(column_label(project, self.book, &self.column))
                    .show_ui(ui, |ui| {
                        for c in &wb.columns {
                            let name = c.meta.short_name.clone();
                            let label = column_label(project, self.book, &name);
                            ui.selectable_value(&mut self.column, name, label);
                        }
                    });
                if self.column != before {
                    self.text = current_formula(project, self.book, &self.column);
                }
            });
            ui.label(
                RichText::new(format!("{} = ", self.column))
                    .monospace()
                    .strong(),
            );
            let output = egui::TextEdit::multiline(&mut self.text)
                .id(edit_id())
                .code_editor()
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .hint_text("e.g. sin(2*pi*A) * 1e3, B - mean(B), if(A > 0, B, NaN)")
                .show(ui);
            let edit = output.response.clone();
            first_field(ui, &edit);
            multiline(ui, &edit);
            self.assist
                .popup(ui, edit_id(), &edit, &mut self.text, 0, &completion);
            ui.label(
                RichText::new(
                    "Type to complete functions and columns (Tab or Enter inserts). Columns by \
                     short name (A) or col(A), col(\"Long name\"), [Book2]Sheet1!col(B). \
                     i = row number. Missing values are NaN.",
                )
                .weak()
                .small(),
            );

            ui.add_space(6.0);
            let lead = self.text.len() - self.text.trim_start().len();
            let formula = self.text.trim().to_owned();
            let formula = formula.as_str();
            let preview =
                (!formula.is_empty()).then(|| self.preview(project, revision, formula).clone());
            let t = crate::theme::tokens(ui.ctx());
            self.error_at = match &preview {
                Some(Err(e)) => novaplot_expr::rendered_error_offset(e, formula).map(|o| o + lead),
                _ => None,
            };
            if let Some(at) = self.error_at {
                // Underline the character the error points at (or the end of the text).
                let chars = self.text[..at].chars().count();
                let first = output.galley.pos_from_cursor(CCursor::new(chars));
                let next = output.galley.pos_from_cursor(CCursor::new(chars + 1));
                let width = (next.left() - first.left()).max(6.0);
                let y = output.galley_pos.y + first.bottom();
                let x = output.galley_pos.x + first.left();
                ui.painter().line_segment(
                    [egui::pos2(x, y), egui::pos2(x + width, y)],
                    egui::Stroke::new(2.0, t.error),
                );
            }
            ui.label(RichText::new("Preview").strong());
            match &preview {
                None => {
                    ui.label(RichText::new("Enter a formula.").weak());
                }
                Some(Ok(Preview { shown, rows })) => {
                    egui::Grid::new("formula_preview")
                        .num_columns(2)
                        .spacing([12.0, 2.0])
                        .show(ui, |ui| {
                            for (i, v) in shown.iter().enumerate() {
                                ui.label(RichText::new(format!("{}", i + 1)).color(t.muted));
                                ui.label(RichText::new(v).monospace());
                                ui.end_row();
                            }
                        });
                    let more = rows.saturating_sub(PREVIEW_ROWS);
                    if more > 0 {
                        ui.label(
                            RichText::new(format!("… {more} more rows"))
                                .small()
                                .color(t.muted),
                        );
                    }
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).monospace().color(t.error));
                }
            }

            ui.add_space(6.0);
            egui::CollapsingHeader::new("Functions")
                .id_salt("formula_functions")
                .show(ui, |ui| self.functions(ui));

            ui.add_space(6.0);
            let ok = matches!(preview, Some(Ok(_)));
            let has_formula = !current_formula(project, self.book, &self.column).is_empty();
            let mut remove = false;
            let footer = keys.footer(
                ui,
                "Apply",
                "Set the formula (Ctrl/⌘+Enter). Undo reverts it.",
                ok,
                |ui| {
                    remove = ui
                        .add_enabled(has_formula, egui::Button::new("Remove formula"))
                        .on_hover_text("Keep the current values but stop recalculating them.")
                        .clicked();
                },
            );
            if footer.main || remove {
                event = Some(FormulaEvent::Apply {
                    book: self.book,
                    column: self.column.clone(),
                    formula: footer.main.then(|| formula.to_owned()),
                });
            }
            footer.cancel
        });
        if event.is_some() || modal.inner || modal.backdrop_response.clicked() {
            self.open = false;
        }
        event
    }

    fn functions(&mut self, ui: &mut Ui) {
        ui.add(
            egui::TextEdit::singleline(&mut self.filter)
                .hint_text("Filter")
                .desired_width(160.0),
        );
        let filter = self.filter.to_lowercase();
        egui::ScrollArea::vertical()
            .max_height(180.0)
            .show(ui, |ui| {
                egui::Grid::new("formula_fn_grid")
                    .num_columns(2)
                    .striped(true)
                    .show(ui, |ui| {
                        for b in novaplot_expr::builtins() {
                            if !filter.is_empty()
                                && !b.name.contains(&filter)
                                && !b.doc.to_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            if ui
                                .link(RichText::new(b.signature).monospace())
                                .on_hover_text("Insert into the formula")
                                .clicked()
                            {
                                self.text.push_str(b.name);
                                self.text.push('(');
                            }
                            ui.label(b.doc);
                            ui.end_row();
                        }
                    });
            });
    }
}

fn current_formula(project: &Project, book: usize, column: &str) -> String {
    project
        .workbooks
        .get(book)
        .and_then(|w| w.column(column))
        .and_then(|c| c.meta.formula.clone())
        .unwrap_or_default()
}

fn column_label(project: &Project, book: usize, column: &str) -> String {
    let meta = project
        .workbooks
        .get(book)
        .and_then(|w| w.column(column))
        .map(|c| &c.meta);
    match meta {
        Some(m) if !m.long_name.is_empty() => format!("{} ({})", m.short_name, m.long_name),
        _ => column.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_session::Session;

    /// Regression: the preview evaluated the formula on every frame (slow on large sheets).
    #[test]
    fn preview_is_evaluated_only_when_its_inputs_change() {
        let mut s = Session::new(Project::demo());
        let mut d = FormulaDialog::default();
        d.open(&s.project, 0, "B");
        let first = d.preview(&s.project, s.revision(), "A * 2").clone();
        assert!(first.is_ok());
        for _ in 0..10 {
            assert_eq!(*d.preview(&s.project, s.revision(), "A * 2"), first);
        }
        assert_eq!(d.evaluations, 1);
        d.preview(&s.project, s.revision(), "A * 3");
        assert_eq!(d.evaluations, 2);
        d.column = "A".into();
        d.preview(&s.project, s.revision(), "A * 3");
        assert_eq!(d.evaluations, 3);
        s.add_column(0, "", "", Some("B * 2")).unwrap();
        d.preview(&s.project, s.revision(), "A * 3");
        assert_eq!(d.evaluations, 4);
    }

    /// Enter in the (multi-line) formula field inserts a line break; Ctrl/⌘+Enter applies and
    /// Esc closes (QOL-71, QOL-72).
    #[test]
    fn enter_in_the_multiline_formula_breaks_the_line() {
        use crate::dialog_keys::test_input::{frame, key};
        use egui::{Key, Modifiers};
        let s = Session::new(Project::demo());
        let ctx = egui::Context::default();
        let mut d = FormulaDialog::default();
        d.open(&s.project, 0, "B");
        d.text = "A * 2".into();
        let show = |d: &mut FormulaDialog, events| {
            frame(&ctx, events, |c| {
                d.show(c, &s.project, s.revision()).is_some()
            })
        };
        show(&mut d, vec![]);
        show(&mut d, vec![]);
        assert!(
            ctx.memory(|m| m.focused()).is_some(),
            "focus in the formula"
        );
        assert!(!show(&mut d, vec![key(Key::Enter, Modifiers::NONE)]));
        assert!(d.open, "Enter in the formula keeps the dialog open");
        assert!(d.text.contains('\n'), "{:?}", d.text);
        assert!(show(&mut d, vec![key(Key::Enter, Modifiers::COMMAND)]));
        assert!(!d.open, "applied");
        d.open(&s.project, 0, "B");
        show(&mut d, vec![]);
        show(&mut d, vec![key(Key::Escape, Modifiers::NONE)]);
        assert!(!d.open, "Esc closes");
    }

    /// Regression: deleting a workbook before the dialog's one made Apply set the formula in
    /// another workbook.
    #[test]
    fn dialog_follows_its_workbook() {
        let mut s = Session::new(Project::demo());
        let first = s.add_workbook(Project::demo().workbooks[0].clone());
        let target = s.add_workbook(Project::demo().workbooks[0].clone());
        let name = s.project.workbooks[target].name.clone();
        let mut d = FormulaDialog::default();
        d.open(&s.project, target, "B");
        s.delete_workbook(first).unwrap();
        assert!(d.follow_book(&s.project));
        assert_eq!(s.project.workbooks[d.book].name, name);
        let now = d.book;
        s.delete_workbook(now).unwrap();
        assert!(!d.follow_book(&s.project));
    }
}
