//! Find/replace and "Go to row" dialogs for worksheets.
//!
//! The dialogs only collect what the user wants; the app moves the grid cursor
//! ([`FindDialog::find_next`]) and changes data through the session, so every replacement is
//! undoable.

use egui::{Id, RichText};

use novaplot_data::ops::{self, FindOptions};
use novaplot_session::{CellEdit, Workbook};

use crate::command_form::{CommandForm, Response};
use crate::commands::{Cmd, spec};
use crate::dialog_keys::DialogKeys;
use crate::workbook_view::{GridState, edit_text};

/// What the user asked for in the find/replace dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindEvent {
    /// Move the cursor to the next match.
    Next,
    /// Replace the match under the cursor, then find the next one.
    Replace,
    /// Replace every match (one undo step).
    ReplaceAll,
}

/// State of the find/replace dialog.
#[derive(Debug, Default)]
pub struct FindDialog {
    /// Whether the dialog is shown.
    pub open: bool,
    /// Show the replace field and buttons.
    pub replace: bool,
    /// Text or number to find.
    pub query: String,
    /// Replacement text.
    pub with: String,
    /// Match upper/lower case exactly.
    pub match_case: bool,
    /// The query must match the whole cell.
    pub whole_cell: bool,
    /// Absolute tolerance for numeric matches, as typed.
    pub tolerance: String,
    /// Search only the columns that were selected when the dialog was opened.
    pub selected_only: bool,
    /// Short names of the columns selected when the dialog was opened (followed by name, so
    /// deleting or moving columns does not widen the search to other columns).
    scope: Vec<String>,
    /// Workbook (sheet) the scope columns belong to.
    scope_book: String,
    /// Result of the last action, shown in the dialog.
    pub status: String,
    just_opened: bool,
}

impl FindDialog {
    /// Opens the dialog (with the replace part if `replace`), remembering the selected columns
    /// of `grid` (the view of `wb`) for "Selected columns only".
    pub fn open(&mut self, replace: bool, grid: Option<&GridState>, wb: &Workbook) {
        self.open = true;
        self.replace = replace;
        self.just_opened = true;
        self.status.clear();
        self.scope = grid
            .map(GridState::selected_columns)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| Some(wb.columns.get(c)?.meta.short_name.clone()))
            .collect();
        self.scope_book.clone_from(&wb.name);
    }

    /// The search options as set in the dialog.
    pub fn options(&self) -> FindOptions {
        FindOptions {
            match_case: self.match_case,
            whole_cell: self.whole_cell,
            numeric_tolerance: self
                .tolerance
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .map_or(0.0, f64::abs),
        }
    }

    /// The columns to search in `wb`: the remembered selection (none in another workbook) or
    /// all.
    pub fn columns(&self, wb: &Workbook) -> Vec<usize> {
        if self.selected_only && !self.scope.is_empty() {
            if wb.name != self.scope_book {
                return Vec::new();
            }
            (0..wb.columns.len())
                .filter(|&c| self.scope.contains(&wb.columns[c].meta.short_name))
                .collect()
        } else {
            (0..wb.columns.len()).collect()
        }
    }

    /// Moves the cursor of `grid` to the next match after it (row by row, wrapping around)
    /// and returns it as (column, data row).
    pub fn find_next(&mut self, wb: &Workbook, grid: &mut GridState) -> Option<(usize, usize)> {
        let cols = self.columns(wb);
        let hit = next_match(
            wb,
            &self.query,
            &self.options(),
            &cols,
            grid.cursor_data_cell(),
        );
        self.status = match hit {
            Some((c, r)) => {
                grid.go_to(c, r);
                format!("Found in {}{}.", wb.columns[c].meta.short_name, r + 1)
            }
            None if self.query.is_empty() => "Enter the text or number to find.".into(),
            None if cols.is_empty() && self.selected_only => format!(
                "None of the selected columns is in {}; untick \"Selected columns only\".",
                wb.name
            ),
            None => format!("\"{}\" was not found.", self.query),
        };
        hit
    }

    /// The edit that replaces the match under the cursor of `grid`, if the cursor cell matches
    /// and is not in a formula column.
    pub fn replace_current(&mut self, wb: &Workbook, grid: &GridState) -> Option<CellEdit> {
        let (c, r) = grid.cursor_data_cell()?;
        if !self.columns(wb).contains(&c) {
            return None;
        }
        let col = wb.columns.get(c)?;
        let cell = col.slice(r..r + 1).ok()?;
        if ops::find(&[&cell], &self.query, &self.options()).is_empty() {
            return None;
        }
        if col.meta.formula.is_some() {
            self.status = format!(
                "Column {} is computed by a formula; its cells are not replaced.",
                col.meta.short_name
            );
            return None;
        }
        match ops::replace(&cell, &self.query, &self.with, &self.options()) {
            Ok((new, _)) => Some(CellEdit {
                column: c,
                row: r,
                text: new.get(0).map(|v| edit_text(&v)).unwrap_or_default(),
            }),
            Err(e) => {
                self.status = format!("Cannot replace: {e}");
                None
            }
        }
    }

    /// Shows the dialog if it is open. `book` names the workbook searched.
    pub fn show(&mut self, ctx: &egui::Context, book: Option<&str>) -> Option<FindEvent> {
        if !self.open {
            return None;
        }
        let mut event = None;
        let mut open = self.open;
        let title = if self.replace { "Replace" } else { "Find" };
        let shown = egui::Window::new(title)
            .id(Id::new("find_dialog"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(ctx.content_rect().right_top() + egui::vec2(-380.0, 90.0))
            .show(ctx, |ui| {
                let keys = DialogKeys::window(ui);
                ui.label(
                    RichText::new(format!("In workbook {}", book.unwrap_or("–")))
                        .weak()
                        .small(),
                );
                egui::Grid::new("find_grid").num_columns(2).show(ui, |ui| {
                    ui.label("Find");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.query)
                            .desired_width(220.0)
                            .hint_text("text or number"),
                    );
                    // Also when Find is chosen again while the dialog is open.
                    if self.just_opened {
                        r.request_focus();
                        self.just_opened = false;
                    }
                    ui.end_row();
                    if self.replace {
                        ui.label("Replace with");
                        ui.add(egui::TextEdit::singleline(&mut self.with).desired_width(220.0));
                        ui.end_row();
                    }
                    ui.label("Tolerance");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.tolerance)
                            .desired_width(80.0)
                            .hint_text("0"),
                    )
                    .on_hover_text(
                        "Numbers match if they differ from the query by at most this much.",
                    );
                    ui.end_row();
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.match_case, "Match case");
                    ui.checkbox(&mut self.whole_cell, "Whole cell")
                        .on_hover_text("The query must match the whole cell text.");
                    ui.add_enabled(
                        !self.scope.is_empty(),
                        egui::Checkbox::new(&mut self.selected_only, "Selected columns only"),
                    )
                    .on_hover_text("Search only the columns selected when the dialog was opened.");
                });
                if !self.status.is_empty() {
                    ui.label(RichText::new(&self.status).weak());
                }
                let footer = keys.footer(
                    ui,
                    "Find next",
                    "Move the cursor to the next match (Enter).",
                    true,
                    |ui| {
                        if self.replace {
                            if ui
                                .button("Replace")
                                .on_hover_text("Replace the match at the cursor and find the next.")
                                .clicked()
                            {
                                event = Some(FindEvent::Replace);
                            }
                            if ui
                            .button("Replace all")
                            .on_hover_text(
                                "Replace every match; formula columns are skipped. One undo step.",
                            )
                            .clicked()
                        {
                            event = Some(FindEvent::ReplaceAll);
                        }
                        } else if ui.small_button("Replace…").clicked() {
                            self.replace = true;
                        }
                    },
                );
                if footer.main {
                    event = Some(FindEvent::Next);
                }
                // Escape belongs to the focused widget: it closes the dialog only when the
                // focus is in the dialog or nowhere, not while the grid (or another panel)
                // handles it (see `DialogKeys::window`).
                footer.cancel
            });
        if shown.and_then(|s| s.inner).unwrap_or(false) {
            open = false;
        }
        self.open = open;
        event
    }
}

/// The first match of `query` in columns `cols` of `wb` after cell `after` (column, data row),
/// row by row and left to right, wrapping around to the top.
pub fn next_match(
    wb: &Workbook,
    query: &str,
    opts: &FindOptions,
    cols: &[usize],
    after: Option<(usize, usize)>,
) -> Option<(usize, usize)> {
    let columns: Vec<_> = cols.iter().filter_map(|&c| wb.columns.get(c)).collect();
    let hits: Vec<(usize, usize)> = ops::find(&columns, query, opts)
        .into_iter()
        .map(|(k, r)| (cols[k], r))
        .collect();
    let key = |(c, r): (usize, usize)| (r, c);
    after
        .and_then(|a| hits.iter().copied().find(|&h| key(h) > key(a)))
        .or_else(|| hits.first().copied())
}

/// State of the "Go to row" dialog.
#[derive(Debug, Default)]
pub struct GoToDialog {
    /// Whether the dialog is shown.
    pub open: bool,
    text: String,
    form: Option<CommandForm>,
}

impl GoToDialog {
    /// Opens the row editor.
    pub fn open(&mut self) {
        self.open = true;
        self.form = None;
    }

    /// Shows the command editor and returns the chosen zero-based row.
    pub fn show(&mut self, ctx: &egui::Context, rows: usize) -> Option<usize> {
        if !self.open {
            return None;
        }
        let form = self.form.get_or_insert_with(|| {
            let field = spec(Cmd::GoToRow).arguments[0].field_schema(rows, Vec::new, String::new);
            CommandForm::single(
                Cmd::GoToRow,
                field,
                Some(&serde_json::json!({"row":self.text.parse::<i64>().ok()})),
            )
        });
        match form.modal(ctx) {
            Response::Cancel => self.open = false,
            Response::Submit(args) => {
                self.text = args["row"].to_string();
                match parse_row(&self.text, rows) {
                    Ok(row) => {
                        self.open = false;
                        return Some(row);
                    }
                    Err(e) => form.error = Some(e),
                }
            }
            Response::Editing | Response::Invalid(_) => {}
        }
        None
    }
}

/// The data row (0-based) for the 1-based row number `text` in a sheet of `rows` rows, or the
/// message to show.
fn parse_row(text: &str, rows: usize) -> Result<usize, String> {
    if rows == 0 {
        return Err("The sheet has no rows yet.".into());
    }
    match text.trim().parse::<usize>() {
        Ok(n) if (1..=rows).contains(&n) => Ok(n - 1),
        _ => Err(format!("Enter a row number from 1 to {rows}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use novaplot_data::{Column, ColumnMeta};

    fn book() -> Workbook {
        Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "B".into(),
            columns: vec![
                Column::from_f64(vec![1.0, 2.0, 3.0, 2.0]).with_meta(ColumnMeta::named("A")),
                Column::from_text(["x", "2", "y", "z"]).with_meta(ColumnMeta::named("T")),
            ],
            metadata: Vec::new(),
            sheet: String::new(),
        }
    }

    fn screen(events: Vec<egui::Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        }
    }

    /// Regression: on an empty sheet "Go to row" offered "Row (1–0)" and accepted row 1.
    #[test]
    fn go_to_row_on_an_empty_sheet() {
        assert!(parse_row("1", 0).is_err());
        assert_eq!(parse_row(" 3 ", 5), Ok(2));
        assert!(parse_row("0", 5).is_err());
        assert!(parse_row("6", 5).unwrap_err().contains("1 to 5"));
        let ctx = egui::Context::default();
        let mut d = GoToDialog::default();
        d.open();
        let mut texts = String::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(screen(Vec::new()), |ui| {
                assert_eq!(d.show(ui.ctx(), 0), None);
            });
            out.textures_delta.clear();
            texts.clear();
            for s in out.shapes {
                if let egui::Shape::Text(t) = s.shape {
                    texts.push_str(t.galley.text());
                }
            }
        }
        assert!(!texts.contains("1–0"), "{texts}");
        assert!(texts.contains("no rows"), "{texts}");
    }

    /// Enter goes to the typed row, Esc closes (QOL-71, QOL-72).
    #[test]
    fn go_to_row_keys() {
        crate::dialog_keys::test_input::enter_and_escape(
            "go to row",
            GoToDialog::default(),
            |d| {
                d.open();
                d.text = "3".into();
            },
            |d, c| d.show(c, 5) == Some(2),
            |d| d.open,
        );
    }

    /// Regression: Escape anywhere closed the find dialog, also while the grid used it to
    /// clear its selection.
    #[test]
    fn escape_closes_find_only_with_focus_in_it_or_nowhere() {
        let ctx = egui::Context::default();
        let mut d = FindDialog::default();
        d.open(false, None, &book());
        let other = Id::new("grid");
        let esc = || {
            screen(vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }])
        };
        let none = || screen(Vec::new());
        let frame = |input: egui::RawInput, d: &mut FindDialog, grid_focus: bool| {
            let mut out = ctx.run_ui(input, |ui| {
                let r = ui.interact(
                    egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(50.0, 50.0)),
                    other,
                    egui::Sense::click(),
                );
                if grid_focus {
                    r.request_focus();
                }
                d.show(ui.ctx(), Some("B"));
            });
            out.textures_delta.clear();
        };
        frame(none(), &mut d, true);
        frame(none(), &mut d, true);
        frame(esc(), &mut d, true);
        assert!(d.open, "Escape in the grid keeps the dialog");
        ctx.memory_mut(|m| m.surrender_focus(other));
        frame(none(), &mut d, false);
        frame(esc(), &mut d, false);
        assert!(!d.open, "Escape with no focus elsewhere closes it");
        d.open(false, None, &book());
        frame(none(), &mut d, false);
        frame(none(), &mut d, false);
        assert!(
            ctx.memory(|m| m.focused()).is_some(),
            "query field has focus"
        );
        frame(esc(), &mut d, false);
        assert!(!d.open, "Escape in the dialog closes it");
    }

    #[test]
    fn next_match_goes_row_by_row_and_wraps() {
        let wb = book();
        let o = FindOptions::default();
        assert_eq!(next_match(&wb, "2", &o, &[0, 1], None), Some((0, 1)));
        assert_eq!(
            next_match(&wb, "2", &o, &[0, 1], Some((0, 1))),
            Some((1, 1))
        );
        assert_eq!(
            next_match(&wb, "2", &o, &[0, 1], Some((1, 1))),
            Some((0, 3))
        );
        assert_eq!(
            next_match(&wb, "2", &o, &[0, 1], Some((0, 3))),
            Some((0, 1))
        );
        assert_eq!(next_match(&wb, "2", &o, &[1], None), Some((1, 1)));
        assert_eq!(next_match(&wb, "nope", &o, &[0, 1], None), None);
    }

    /// Regression: "Selected columns only" kept column indices, so after deleting or moving
    /// a column (or in another workbook) it searched and replaced in other columns.
    #[test]
    fn selected_columns_are_followed_by_name() {
        let mut wb = book();
        let mut grid = GridState::default();
        grid.select_block(1..2, 0..wb.rows());
        let mut d = FindDialog::default();
        d.open(true, Some(&grid), &wb);
        d.selected_only = true;
        assert_eq!(d.columns(&wb), [1]);
        let t = wb.columns.remove(1);
        wb.columns.insert(0, t);
        assert_eq!(d.columns(&wb), [0], "the column moved");
        wb.columns.remove(0);
        assert!(d.columns(&wb).is_empty(), "the column is gone");
        let mut other = book();
        other.name = "Other".into();
        assert!(d.columns(&other).is_empty(), "another workbook");
        d.query = "x".into();
        assert_eq!(d.find_next(&other, &mut grid), None);
        assert!(d.status.contains("Selected columns only"), "{}", d.status);
    }

    #[test]
    fn find_next_moves_the_cursor_and_replace_builds_an_edit() {
        let wb = book();
        let mut grid = GridState::default();
        let mut d = FindDialog::default();
        d.open(true, Some(&grid), &wb);
        d.query = "y".into();
        assert_eq!(d.find_next(&wb, &mut grid), Some((1, 2)));
        assert_eq!(grid.cursor_data_cell(), Some((1, 2)));
        assert!(d.status.contains("T3"), "{}", d.status);
        d.with = "why".into();
        assert_eq!(
            d.replace_current(&wb, &grid),
            Some(CellEdit {
                column: 1,
                row: 2,
                text: "why".into()
            })
        );
        d.query = "3".into();
        d.find_next(&wb, &mut grid);
        assert_eq!(grid.cursor_data_cell(), Some((0, 2)));
        d.with = "x".into();
        assert_eq!(d.replace_current(&wb, &grid), None, "{}", d.status);
        assert!(d.status.contains("Cannot replace"), "{}", d.status);
    }
}
