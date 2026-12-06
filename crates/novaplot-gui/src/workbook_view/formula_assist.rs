//! Autocompletion popup for formula fields: the formula dialog and `=…` typed into a cell
//! (QOL-33). Proposals come from [`novaplot_expr::completions`]; ↑/↓ choose, Tab/Enter
//! accept, Esc closes the list.

use egui::text::{CCursor, CCursorRange};
use egui::{Context, Id, Key, Modifiers, Response, RichText, Ui};
use novaplot_expr::{Completion, CompletionColumn, CompletionContext, CompletionSheet};
use novaplot_session::{Project, Workbook};

use crate::theme;

/// Proposals shown at most.
const SHOWN: usize = 8;

/// State of the popup of one formula field.
#[derive(Debug, Default, Clone)]
pub struct FormulaAssist {
    /// Index of the highlighted proposal.
    selected: usize,
    /// The text before the cursor the highlight belongs to; another one starts at the top.
    for_prefix: String,
    /// The text for which Esc closed the list; it opens again when the text changes.
    dismissed: Option<String>,
    /// Whether the list was shown in the last frame (keys go to it only then).
    shown: bool,
}

/// The columns of `wb`, for completion.
fn columns(wb: &Workbook) -> Vec<CompletionColumn> {
    wb.columns
        .iter()
        .map(|c| CompletionColumn {
            short_name: c.meta.short_name.clone(),
            long_name: c.meta.long_name.clone(),
        })
        .collect()
}

/// What can be completed in a formula of workbook `book`: its columns and the other sheets.
pub fn project_context(project: &Project, book: usize) -> CompletionContext {
    CompletionContext {
        columns: project.workbooks.get(book).map(columns).unwrap_or_default(),
        sheets: project
            .workbooks
            .iter()
            .enumerate()
            .filter(|&(b, _)| b != book)
            .map(|(_, w)| CompletionSheet {
                book: w.book_name().to_owned(),
                sheet: w.sheet_name().to_owned(),
                columns: columns(w),
            })
            .collect(),
    }
}

/// What can be completed in a formula typed into a cell of `wb`: its columns.
pub fn sheet_context(wb: &Workbook) -> CompletionContext {
    CompletionContext {
        columns: columns(wb),
        sheets: Vec::new(),
    }
}

/// The byte offset of the cursor in the text edit `id` holding `text`, if nothing is selected.
fn cursor(ctx: &Context, id: Id, text: &str) -> Option<usize> {
    let range = egui::TextEdit::load_state(ctx, id)?.cursor.char_range()?;
    if range.primary != range.secondary {
        return None;
    }
    Some(
        text.char_indices()
            .nth(range.primary.index.into())
            .map_or(text.len(), |(i, _)| i),
    )
}

impl FormulaAssist {
    /// The proposals for the text edit `id` now, with the cursor's byte offset. `skip` is the
    /// number of leading bytes that are not part of the formula (the `=` of a cell). Only
    /// while the field has the focus, unless `focus` is false.
    fn proposals(
        &self,
        ctx: &Context,
        id: Id,
        text: &str,
        skip: usize,
        context: &CompletionContext,
        focus: bool,
    ) -> Option<(usize, Vec<Completion>)> {
        if self.dismissed.as_deref() == Some(text) || (focus && !ctx.memory(|m| m.has_focus(id))) {
            return None;
        }
        let at = cursor(ctx, id, text).filter(|&at| at >= skip)?;
        let formula = text.get(skip..at)?;
        let list = novaplot_expr::completions(formula, context);
        (!list.is_empty()).then_some((at, list))
    }

    /// Whether the list is open (it was shown in the last frame).
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.shown
    }

    /// Whether there is something to propose for `text` now. The field should then lock the
    /// focus ([`egui::TextEdit::lock_focus`]), or egui moves it away when Tab accepts.
    pub fn has_proposals(
        &self,
        ctx: &Context,
        id: Id,
        text: &str,
        skip: usize,
        context: &CompletionContext,
    ) -> bool {
        self.proposals(ctx, id, text, skip, context, false)
            .is_some()
    }

    /// Handles ↑/↓, Tab, Enter and Esc while the list is open. Call it before the text edit
    /// `id` and before anything else reads these keys. `true` if `text` changed.
    pub fn keys(
        &mut self,
        ctx: &Context,
        id: Id,
        text: &mut String,
        skip: usize,
        context: &CompletionContext,
    ) -> bool {
        if !self.shown {
            return false;
        }
        // egui has already moved the focus away on Tab or Esc at the start of the frame; the
        // list was shown in the last frame, so the field had it.
        let Some((at, list)) = self.proposals(ctx, id, text, skip, context, false) else {
            return false;
        };
        let n = list.len().min(SHOWN);
        let (down, up, accept, close) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Tab)
                    || i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if down {
            self.selected = (self.selected + 1) % n;
        }
        if up {
            self.selected = (self.selected + n - 1) % n;
        }
        if close || accept {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        if close {
            self.dismissed = Some(text.clone());
            self.shown = false;
        }
        if accept {
            let chosen = &list[self.selected.min(n - 1)];
            self.accept(ctx, id, text, skip, at, chosen);
            return true;
        }
        false
    }

    /// Replaces the fragment before byte `at` by `chosen` and puts the cursor after it.
    fn accept(
        &mut self,
        ctx: &Context,
        id: Id,
        text: &mut String,
        skip: usize,
        at: usize,
        chosen: &Completion,
    ) {
        let head = format!("{}{}", &text[..skip], chosen.apply(&text[skip..at]));
        let caret = head.chars().count();
        *text = format!("{head}{}", &text[at..]);
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(CCursorRange::one(CCursor::new(caret))));
        state.store(ctx, id);
        self.selected = 0;
        self.shown = false;
    }

    /// Shows the list under the text edit `r` (id `id`) while there are proposals. Call it
    /// after the text edit. `true` if a click on a proposal changed `text`.
    pub fn popup(
        &mut self,
        ui: &Ui,
        id: Id,
        r: &Response,
        text: &mut String,
        skip: usize,
        context: &CompletionContext,
    ) -> bool {
        let ctx = ui.ctx().clone();
        let Some((at, list)) = self.proposals(&ctx, id, text, skip, context, true) else {
            self.shown = false;
            return false;
        };
        let prefix = &text[..at];
        if self.for_prefix != prefix {
            self.for_prefix = prefix.to_owned();
            self.selected = 0;
        }
        self.selected = self.selected.min(list.len().min(SHOWN) - 1);
        self.shown = true;
        let t = theme::tokens(&ctx);
        let mut clicked = None;
        egui::Area::new(id.with("completions"))
            .order(egui::Order::Foreground)
            .fixed_pos(r.rect.left_bottom())
            .show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(480.0);
                    for (k, c) in list.iter().take(SHOWN).enumerate() {
                        let label = RichText::new(&c.label).monospace();
                        let row = ui
                            .horizontal(|ui| {
                                let pick = ui.selectable_label(k == self.selected, label);
                                ui.label(RichText::new(&c.detail).small().color(t.muted));
                                pick
                            })
                            .inner;
                        if row.clicked() {
                            clicked = Some(k);
                        }
                    }
                    if list.len() > SHOWN {
                        ui.label(
                            RichText::new(format!("… {} more", list.len() - SHOWN))
                                .small()
                                .color(t.muted),
                        );
                    }
                    ui.label(
                        RichText::new("Tab or Enter inserts, Esc closes")
                            .small()
                            .color(t.muted),
                    );
                });
            });
        if let Some(k) = clicked {
            self.accept(&ctx, id, text, skip, at, &list[k]);
            ctx.memory_mut(|m| m.request_focus(id));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::{GridEvent, GridState, show};
    use egui::Event;
    use novaplot_data::{Column, ColumnMeta};

    use super::*;

    fn book() -> Workbook {
        let mut a = ColumnMeta::named("A");
        a.long_name = "Time".into();
        Workbook {
            view: Default::default(),
            doc: Default::default(),
            name: "B".into(),
            columns: vec![
                Column::from_f64(vec![1.0, 2.0, 3.0]).with_meta(a),
                Column::from_f64(vec![f64::NAN; 3]).with_meta(ColumnMeta::named("B")),
            ],
            metadata: Vec::new(),
            sheet: String::new(),
        }
    }

    fn frame(
        ctx: &Context,
        wb: &Workbook,
        st: &mut GridState,
        events: Vec<Event>,
    ) -> Vec<GridEvent> {
        let mut out = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let mut full = ctx.run_ui(input, |ui| out = show(ui, 0, wb, st));
        full.textures_delta.clear();
        out
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    /// A focused grid with `text` typed into the first data cell of column B.
    fn typed(wb: &Workbook, text: &str) -> (Context, GridState) {
        let ctx = Context::default();
        let mut st = GridState {
            want_focus: true,
            ..Default::default()
        };
        frame(&ctx, wb, &mut st, vec![]);
        frame(&ctx, wb, &mut st, vec![]);
        st.go_to(1, 0);
        frame(&ctx, wb, &mut st, vec![Event::Text(text.into())]);
        frame(&ctx, wb, &mut st, vec![]);
        (ctx, st)
    }

    fn editing(st: &GridState) -> Option<&str> {
        st.editing.as_ref().map(|e| e.text.as_str())
    }

    fn list_open(st: &GridState) -> bool {
        st.editing.as_ref().is_some_and(|e| e.assist.is_open())
    }

    /// QOL-33: `=si` in a cell lists the functions; Tab inserts the chosen one, and the
    /// formula is then set with Enter.
    #[test]
    fn tab_inserts_the_completion_in_a_cell() {
        let wb = book();
        let (ctx, mut st) = typed(&wb, "=si");
        assert!(list_open(&st), "the list is open");
        frame(&ctx, &wb, &mut st, vec![key(Key::Tab)]);
        assert_eq!(
            editing(&st),
            Some("=sin("),
            "first function starting with si"
        );
        frame(&ctx, &wb, &mut st, vec![Event::Text("A)".into())]);
        let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Enter)]);
        assert_eq!(
            ev,
            vec![GridEvent::SetFormula {
                column: 1,
                formula: "sin(A)".into()
            }]
        );
    }

    /// ↓ chooses the next proposal, Enter inserts it; long names come as `col("…")`.
    #[test]
    fn arrow_down_and_enter_choose_another_completion() {
        let wb = book();
        let (ctx, mut st) = typed(&wb, "=ti");
        assert!(list_open(&st));
        frame(&ctx, &wb, &mut st, vec![key(Key::Enter)]);
        assert_eq!(editing(&st), Some("=col(\"Time\")"));
        let (ctx, mut st) = typed(&wb, "=si");
        frame(&ctx, &wb, &mut st, vec![key(Key::ArrowDown)]);
        frame(&ctx, &wb, &mut st, vec![key(Key::Enter)]);
        let text = editing(&st).expect("still editing");
        assert!(text.starts_with("=si") && text.ends_with('('), "{text}");
        assert_ne!(text, "=sin(", "the second proposal");
    }

    /// Esc closes the list and keeps the edit; a second Esc cancels the edit.
    #[test]
    fn escape_closes_the_list_first() {
        let wb = book();
        let (ctx, mut st) = typed(&wb, "=si");
        frame(&ctx, &wb, &mut st, vec![key(Key::Escape)]);
        frame(&ctx, &wb, &mut st, vec![]);
        assert_eq!(editing(&st), Some("=si"), "the edit stays");
        assert!(!list_open(&st), "the list is closed");
        frame(&ctx, &wb, &mut st, vec![key(Key::Escape)]);
        assert_eq!(editing(&st), None, "cancelled");
    }

    /// Plain values get no list, and Enter commits them as before.
    #[test]
    fn values_get_no_list() {
        let wb = book();
        let (ctx, mut st) = typed(&wb, "si");
        assert!(!list_open(&st));
        let ev = frame(&ctx, &wb, &mut st, vec![key(Key::Enter)]);
        assert!(matches!(ev.as_slice(), [GridEvent::Edit(_)]), "{ev:?}");
    }

    /// The other sheets of the project are offered in the dialog's context.
    #[test]
    fn project_context_lists_other_sheets() {
        let mut project = Project::demo();
        let mut other = project.workbooks[0].clone();
        other.name = "Book9".into();
        project.workbooks.push(other);
        let c = project_context(&project, 0);
        assert_eq!(c.columns.len(), project.workbooks[0].columns.len());
        assert!(c.sheets.iter().any(|s| s.qualifier() == "[Book9]Sheet1!"));
    }
}
