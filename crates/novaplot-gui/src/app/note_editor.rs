//! A note keeps a whole-document draft until focus leaves it. The active block uses
//! a native multiline text field. All stored selections are byte ranges in the draft.

use super::*;
use egui::text::{CCursor, CCursorRange};
use novaplot_text::note::{self, Kind};
use std::ops::Range;

fn block_at(text: &str, at: usize) -> Range<usize> {
    note::blocks(text)
        .into_iter()
        .find(|b| b.range.end >= at)
        .map_or(text.len()..text.len(), |b| b.range)
}

pub(super) fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |p| p.0)
}

fn mark(ctx: &egui::Context, id: Id, text: &str, anchor: usize, caret: usize) {
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(text[..anchor].chars().count()),
        CCursor::new(text[..caret].chars().count()),
    )));
    state.store(ctx, id);
}

fn select(ctx: &egui::Context, id: Id, text: &str, range: Range<usize>) {
    select_ends(ctx, id, text, range.start, range.end);
}

pub(super) fn select_ends(ctx: &egui::Context, id: Id, text: &str, anchor: usize, caret: usize) {
    let range = anchor.min(caret)..anchor.max(caret);
    let mut block = block_at(text, range.start);
    // A selection may begin between the two bytes of a CRLF line ending.
    block.start = block.start.min(range.start);
    block.end = block.end.max(block_at(text, range.end).end);
    mark(
        ctx,
        id.with("field"),
        &text[block.clone()],
        anchor - block.start,
        caret - block.start,
    );
    ctx.data_mut(|d| {
        d.insert_temp(id.with("block"), block);
        d.insert_temp(id.with("focus"), true);
    });
}

pub(super) fn place_cursor(ctx: &egui::Context, id: Id, text: &str, at: usize) {
    select(ctx, id, text, at..at);
}

fn current_block(ctx: &egui::Context, id: Id, text: &str) -> Range<usize> {
    ctx.data(|d| d.get_temp::<Range<usize>>(id.with("block")))
        .filter(|r| text.get(r.clone()).is_some())
        .unwrap_or_else(|| block_at(text, 0))
}

fn selection(ctx: &egui::Context, id: Id, text: &str) -> Range<usize> {
    let block = current_block(ctx, id, text);
    let Some(c) =
        egui::TextEdit::load_state(ctx, id.with("field")).and_then(|s| s.cursor.char_range())
    else {
        return block.start..block.start;
    };
    let (a, b) = (c.primary.index.0, c.secondary.index.0);
    block.start + byte_at(&text[block.clone()], a.min(b))
        ..block.start + byte_at(&text[block.clone()], a.max(b))
}

fn word(text: &str, range: Range<usize>) -> Range<usize> {
    if !range.is_empty() {
        return range;
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let a = text[..range.start].trim_end_matches(is_word).len();
    let b = text.len() - text[range.end..].trim_start_matches(is_word).len();
    a..b
}

#[derive(Clone, Debug)]
enum Picker {
    Link {
        query: String,
        row: usize,
        typed: bool,
    },
    Colour {
        bg: bool,
        value: egui::Color32,
    },
    Size(f32),
}

/// One reversible source edit. Keeping just the changed bytes lets typing in a large note
/// share a history across block fields without retaining a whole document per keystroke.
#[derive(Clone)]
struct Edit {
    at: usize,
    removed: String,
    inserted: String,
}

#[derive(Default, Clone)]
struct LocalHistory {
    undo: std::collections::VecDeque<Edit>,
    redo: Vec<Edit>,
}

fn save_draft(ctx: &egui::Context, id: Id, text: String) {
    ctx.data_mut(|d| {
        if let Some(old) = d.get_temp::<String>(id)
            && old != text
        {
            let prefix = old
                .chars()
                .zip(text.chars())
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len_utf8())
                .sum::<usize>();
            let suffix = old[prefix..]
                .chars()
                .rev()
                .zip(text[prefix..].chars().rev())
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a.len_utf8())
                .sum::<usize>();
            let history = d.get_temp_mut_or_default::<LocalHistory>(id.with("history"));
            history.undo.push_back(Edit {
                at: prefix,
                removed: old[prefix..old.len() - suffix].to_owned(),
                inserted: text[prefix..text.len() - suffix].to_owned(),
            });
            if history.undo.len() > 250 {
                history.undo.pop_front();
            }
            history.redo.clear();
        }
        d.insert_temp(id, text);
    });
}

fn replay(ctx: &egui::Context, id: Id, text: &mut String, redo: bool) {
    let at = ctx.data_mut(|d| {
        let history = d.get_temp_mut_or_default::<LocalHistory>(id.with("history"));
        let edit = if redo {
            history.redo.pop()?
        } else {
            history.undo.pop_back()?
        };
        let (old, new) = if redo {
            (&edit.removed, &edit.inserted)
        } else {
            (&edit.inserted, &edit.removed)
        };
        let end = edit.at + old.len();
        if text.get(edit.at..end) != Some(old.as_str()) {
            return None;
        }
        text.replace_range(edit.at..end, new);
        let at = edit.at + new.len();
        if redo {
            history.undo.push_back(edit);
        } else {
            history.redo.push(edit);
        }
        d.insert_temp(id, text.clone());
        Some(at)
    });
    if let Some(at) = at {
        place_cursor(ctx, id, text, at);
    }
}

impl Viewer<'_> {
    pub(super) fn note_editor(&mut self, ui: &mut Ui, index: usize, id: Id, mut text: String) {
        let ctx = ui.ctx().clone();
        let field = id.with("field");
        let picker_id = id.with("picker");
        let mut picker = ctx.data(|d| d.get_temp::<Picker>(picker_id));
        let pending = id.with("focus");
        let focused = ctx.memory(|m| m.has_focus(field));
        if focused && picker.is_none() {
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))))
                && let Ok(mut clipboard) = arboard::Clipboard::new()
                && let (Ok(plain), Ok(html)) = (clipboard.get().text(), clipboard.get().html())
            {
                ctx.input_mut(|i| {
                    for event in &mut i.events {
                        if let egui::Event::Paste(value) = event
                            && *value == plain
                        {
                            *value = novaplot_io::clipboard::note_markdown(&html);
                        }
                    }
                });
            }
            let redo = ctx.input_mut(|i| {
                i.consume_key(
                    egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
                    egui::Key::Z,
                ) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y)
            });
            if redo || ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
                replay(&ctx, id, &mut text, redo);
            }
        }
        let mut block = current_block(&ctx, id, &text);
        let navigating = focused
            && picker.is_none()
            && ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key {
                            pressed: true,
                            key: egui::Key::ArrowLeft
                                | egui::Key::ArrowRight
                                | egui::Key::ArrowUp
                                | egui::Key::ArrowDown
                                | egui::Key::Home
                                | egui::Key::End,
                            ..
                        }
                    )
                })
            });
        let key = |k| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k));
        let mut confirm = false;
        if let Some(Picker::Link { row, .. }) = &mut picker {
            if key(egui::Key::ArrowDown) {
                *row = row.saturating_add(1);
            }
            if key(egui::Key::ArrowUp) {
                *row = row.saturating_sub(1);
            }
            confirm = key(egui::Key::Enter);
        }
        let escape = ctx.input(|i| {
            i.raw.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Escape,
                        pressed: true,
                        ..
                    }
                )
            })
        });
        let cancel_picker = picker.is_some() && escape;
        if cancel_picker {
            picker = None;
            ctx.data_mut(|d| d.insert_temp(pending, true));
        }
        if focused && picker.is_none() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
                block = 0..text.len();
                mark(&ctx, field, &text, 0, text.len());
            } else if navigating
                && let Some(mut state) = egui::TextEdit::load_state(&ctx, field)
                && let Some(mut cursor) = state.cursor.char_range()
            {
                // Give the native field the surrounding source for word, visual-line
                // and document movement. Translate both ends to keep the direction.
                let offset = text[..block.start].chars().count();
                cursor.primary.index.0 += offset;
                cursor.secondary.index.0 += offset;
                state.cursor.set_char_range(Some(cursor));
                state.store(&ctx, field);
                block = 0..text.len();
            }
        }
        let inside = ui.rect_contains_pointer(ui.available_rect_before_wrap());
        let mut pointer = note_render::NotePointer::new(ui);
        let mut source = text[block.clone()].to_owned();
        let old_len = source.len();
        let mut switch = None;
        let mut focus_again = false;
        let r = egui::ScrollArea::vertical()
            .id_salt(id.with("edit_scroll"))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if block.start > 0 {
                    switch = self
                        .note_contents(ui, &text[..block.start], 1.0, true, &mut pointer)
                        .map(|h| (0, h));
                }
                let r = egui::TextEdit::multiline(&mut source)
                    .id(field)
                    .desired_width(f32::INFINITY)
                    .desired_rows(1)
                    .font(egui::FontId::proportional(self.prefs.note_font_size as f32))
                    .margin(egui::Margin::same(8))
                    .show(ui);
                pointer.observe(r.response.rect, |pos| {
                    block.start
                        + byte_at(
                            &source,
                            r.galley.cursor_from_pos(pos - r.galley_pos).index.0,
                        )
                });
                if let Some(pos) = r.response.interact_pointer_pos()
                    && r.response.rect.contains(pos)
                {
                    let at = byte_at(
                        &source,
                        r.galley.cursor_from_pos(pos - r.galley_pos).index.0,
                    );
                    if r.response.clicked() && ui.input(|i| i.modifiers.command || i.modifiers.ctrl)
                    {
                        for target in note::links(&source) {
                            let r = note::source_range(&source, target);
                            let start = source[..r.start].rfind("[[").unwrap_or(r.start);
                            let end = source[r.end..].find("]]").map_or(r.end, |v| r.end + v + 2);
                            if (start..end).contains(&at) {
                                self.actions.push(Action::OpenLink(target.to_owned()));
                                break;
                            }
                        }
                    }
                }
                let tail = &text[block.end..];
                let tail = tail
                    .strip_prefix("\r\n")
                    .or_else(|| tail.strip_prefix('\n'))
                    .unwrap_or(tail);
                pointer.base = text.len() - tail.len();
                if !tail.is_empty()
                    && let Some(h) = self.note_contents(ui, tail, 1.0, true, &mut pointer)
                {
                    switch = Some((text.len() - tail.len(), h));
                }
                r.response
            })
            .inner;
        let changed = text[block.clone()] != source;
        if changed {
            text.replace_range(block.clone(), &source);
            block.end = block.start + source.len();
        }
        ctx.data_mut(|d| d.insert_temp(id.with("block"), block.clone()));
        if navigating
            && let Some(cursor) =
                egui::TextEdit::load_state(&ctx, field).and_then(|s| s.cursor.char_range())
        {
            let src = &text[block.clone()];
            select_ends(
                &ctx,
                id,
                &text,
                block.start + byte_at(src, cursor.secondary.index.0),
                block.start + byte_at(src, cursor.primary.index.0),
            );
            if current_block(&ctx, id, &text) != block {
                ctx.request_discard("Render the blocks outside the new note selection");
            }
        }
        if changed {
            let caret = selection(&ctx, id, &text).end;
            if block != block_at(&text, caret) {
                place_cursor(&ctx, id, &text, caret);
                focus_again = true;
            }
            if let Some((_, query)) = text[block.start..caret].rsplit_once("[[")
                && !query.contains([']', '\n', '|'])
            {
                let start = caret - query.len() - 2;
                if !text[..start].ends_with('\\') {
                    picker = Some(Picker::Link {
                        query: query.to_owned(),
                        row: 0,
                        typed: true,
                    });
                    ctx.data_mut(|d| d.insert_temp(id.with("target"), start..caret));
                }
            } else if matches!(picker, Some(Picker::Link { typed: true, .. })) {
                picker = None;
            }
        }
        let had_picker = picker.is_some();
        if let Some(p) = &mut picker {
            let target = ctx
                .data(|d| d.get_temp::<Range<usize>>(id.with("target")))
                .unwrap_or(block.start..block.start);
            if text.get(target.clone()).is_none() {
                picker = None;
            } else if let Some(selected) = self.note_picker(ui, id, p, confirm, &mut text, target) {
                select(&ctx, id, &text, selected);
                picker = None;
                focus_again = true;
            }
        }
        if let Some((base, h)) = switch {
            let base = if base > block.start {
                base + source.len() - old_len
            } else {
                base
            };
            match h {
                note_render::Hit::Edit(pos) => {
                    place_cursor(&ctx, id, &text, base + pos);
                    focus_again = true;
                }
                note_render::Hit::Open(name) => self.actions.push(Action::OpenLink(name)),
                note_render::Hit::Toggle(pos) => {
                    let p = base + pos;
                    let value = if &text[p..p + 1] == " " { "x" } else { " " };
                    text.replace_range(p..p + 1, value);
                    focus_again = true;
                }
            }
        }
        if !changed {
            if let Some(name) = self.dropped_document(ui, self.project.notes[index].doc.id, inside)
            {
                let link = format!("[[{name}]]");
                text.insert_str(pointer.at, &link);
                place_cursor(&ctx, id, &text, pointer.at + link.len());
                focus_again = true;
            } else if let Some((anchor, caret)) = pointer.drag(ui, id, inside)
                && text.is_char_boundary(anchor)
                && text.is_char_boundary(caret)
            {
                select_ends(&ctx, id, &text, anchor, caret);
                focus_again = true;
            }
        }
        if let Some(p) = picker {
            ctx.data_mut(|d| d.insert_temp(picker_id, p));
        } else {
            ctx.data_mut(|d| d.remove::<Picker>(picker_id));
        }
        let pending_focus = ctx.data(|d| d.get_temp::<bool>(pending)).is_some();
        if pending_focus || focus_again {
            if !had_picker || focus_again {
                r.request_focus();
            }
            if r.has_focus() {
                ctx.data_mut(|d| d.remove::<bool>(pending));
            }
        } else if !r.has_focus() && !had_picker {
            let on_toolbar = !escape
                && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| {
                    ctx.data(|d| d.get_temp::<egui::Rect>(Id::new("context toolbar rect")))
                        .is_some_and(|rect| rect.contains(p))
                });
            if !on_toolbar && !egui::Popup::is_any_open(&ctx) {
                ctx.data_mut(|d| {
                    d.remove::<String>(id);
                    d.remove::<Range<usize>>(id.with("block"));
                    d.remove::<LocalHistory>(id.with("history"));
                });
                if text != self.project.notes[index].text {
                    self.actions.push(Action::Doc(DocOp::NoteText(index, text)));
                }
                return;
            }
        }
        save_draft(&ctx, id, text);
    }

    fn note_picker(
        &self,
        ui: &mut Ui,
        id: Id,
        picker: &mut Picker,
        confirm: bool,
        text: &mut String,
        target: Range<usize>,
    ) -> Option<Range<usize>> {
        let mut result = None;
        let title = match picker {
            Picker::Link { .. } => "Link to document",
            Picker::Colour { bg: true, .. } => "Highlight",
            Picker::Colour { .. } => "Text colour",
            Picker::Size(_) => "Relative text size",
        };
        let tokens = crate::theme::tokens(ui.ctx());
        egui::Window::new(title)
            .id(id.with("chooser"))
            .collapsible(false)
            .resizable(false)
            .show(ui.ctx(), |ui| match picker {
                Picker::Link { query, row, typed } => {
                    if !*typed {
                        let response = ui.text_edit_singleline(query);
                        if response.changed() {
                            *row = 0;
                        }
                        if !ui.memory(|m| m.has_focus(response.id)) {
                            response.request_focus();
                        }
                    }
                    let p = self.project;
                    let mut docs = Vec::new();
                    for w in p.workbooks.iter() {
                        if w.is_first_sheet() {
                            docs.push((w.name.clone(), crate::icons::IC_WORKBOOK, &w.doc.folder));
                        }
                        docs.push((
                            format!("{}/{}", w.book_name(), w.sheet_name()),
                            crate::icons::IC_SHEET,
                            &w.doc.folder,
                        ));
                    }
                    docs.extend(
                        p.graphs
                            .iter()
                            .map(|g| (g.name.clone(), crate::icons::IC_GRAPH, &g.doc.folder)),
                    );
                    docs.extend(
                        p.notes
                            .iter()
                            .map(|n| (n.name.clone(), crate::icons::IC_NOTE, &n.doc.folder)),
                    );
                    let query = query.to_lowercase();
                    let mut ranked = docs
                        .into_iter()
                        .filter_map(|doc| {
                            fuzzy_score(&doc.0.to_lowercase(), &query).map(|score| (score, doc))
                        })
                        .collect::<Vec<_>>();
                    ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
                    *row = (*row).min(ranked.len().saturating_sub(1));
                    egui::ScrollArea::vertical()
                        .max_height(240.0)
                        .show(ui, |ui| {
                            for (i, (_, (name, icon, folder))) in ranked.into_iter().enumerate() {
                                let r = ui.selectable_label(
                                    i == *row,
                                    format!("{icon}  {name}   {folder}"),
                                );
                                if r.clicked() || (confirm && i == *row) {
                                    let link = if *typed || target.is_empty() {
                                        format!("[[{name}]]")
                                    } else {
                                        format!("[[{name}|{}]]", &text[target.clone()])
                                    };
                                    let end = replace(text, target.clone(), &link).end;
                                    result = Some(end..end);
                                    break;
                                }
                            }
                        });
                }
                Picker::Colour { bg, value } => {
                    let mut apply = false;
                    ui.horizontal(|ui| {
                        for c in [
                            tokens.text,
                            tokens.accent,
                            tokens.error,
                            tokens.warning,
                            tokens.success,
                            tokens.info,
                            tokens.selection,
                        ] {
                            if ui.add(egui::Button::new("  ").fill(c)).clicked() {
                                *value = c;
                                apply = true;
                            }
                        }
                    });
                    ui.color_edit_button_srgba(value);
                    if apply || ui.button("Apply").clicked() {
                        let hex = format!("#{:02x}{:02x}{:02x}", value.r(), value.g(), value.b());
                        let r = word(text, target.clone());
                        result = Some(attribute(text, r, if *bg { "bg" } else { "color" }, &hex));
                    }
                }
                Picker::Size(value) => {
                    ui.add(egui::DragValue::new(value).speed(0.05).range(0.25..=8.0));
                    if ui.button("Apply").clicked() {
                        let r = word(text, target.clone());
                        result = Some(attribute(text, r, "size", &value.to_string()));
                    }
                }
            });
        result
    }
}

impl Viewer<'_> {
    pub(super) fn dropped_document(
        &self,
        ui: &Ui,
        id: novaplot_session::DocId,
        inside: bool,
    ) -> Option<String> {
        use crate::dnd::{self, Payload};
        let project = self.project;
        let target = self.canvas.note_drop;
        if let Some(source) = egui::DragAndDrop::payload::<Tab>(ui.ctx()) {
            if target == Some(id) && ui.input(|i| i.pointer.primary_released()) {
                egui::DragAndDrop::clear_payload(ui.ctx());
                return doc_name(project, *source);
            }
            return None;
        }
        if !target.map_or(inside, |target| target == id) {
            return None;
        }
        let payload = dnd::payload(ui.ctx())?;
        let name = match *payload {
            Payload::Workbook(i) => project.workbooks.get(i)?.book_name().to_owned(),
            Payload::Sheet(i) => {
                let w = project.workbooks.get(i)?;
                format!("{}/{}", w.book_name(), w.sheet_name())
            }
            Payload::Note(i) => project.notes.get(i)?.name.clone(),
            Payload::Graph(i) => project.graphs.get(i)?.name.clone(),
            _ => return None,
        };
        dnd::released(ui.ctx()).then_some(name)
    }
}

fn marker(cmd: Cmd) -> Option<&'static str> {
    Some(match cmd {
        Cmd::NoteBold => "**",
        Cmd::NoteItalic => "*",
        Cmd::NoteStrike => "~~",
        Cmd::NoteCode => "`",
        Cmd::NoteMath => "$",
        _ => return None,
    })
}

fn prefix(cmd: Cmd) -> Option<&'static str> {
    Some(match cmd {
        Cmd::NoteH1 => "# ",
        Cmd::NoteH2 => "## ",
        Cmd::NoteH3 => "### ",
        Cmd::NoteParagraph => "",
        Cmd::NoteBullets => "- ",
        Cmd::NoteNumbers => "1. ",
        Cmd::NoteChecklist => "- [ ] ",
        Cmd::NoteQuote => "> ",
        _ => return None,
    })
}

fn line_range(text: &str, range: Range<usize>) -> Range<usize> {
    let a = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = if !range.is_empty() && text[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        range.end
    };
    a..text[end..].find('\n').map_or(text.len(), |i| i + end)
}

fn replace(text: &mut String, range: Range<usize>, value: &str) -> Range<usize> {
    let a = range.start;
    text.replace_range(range, value);
    a..a + value.len()
}

fn wrap(text: &mut String, r: Range<usize>, left: &str, right: &str) -> Range<usize> {
    text.insert_str(r.end, right);
    text.insert_str(r.start, left);
    r.start + left.len()..r.end + left.len()
}

fn attribute(text: &mut String, r: Range<usize>, key: &str, value: &str) -> Range<usize> {
    if text[..r.start].ends_with('[')
        && let Some(attrs) = text[r.end..].strip_prefix("]{")
        && let Some(end) = attrs.find('}')
    {
        let attrs = &attrs[..end];
        if let Some(old) = attrs
            .split_whitespace()
            .find_map(|s| s.split_once('=').filter(|(k, _)| *k == key).map(|p| p.1))
        {
            let range = note::source_range(text, old);
            text.replace_range(range, value);
        } else {
            text.insert_str(r.end + 2 + end, &format!(" {key}={value}"));
        }
        return r;
    }
    wrap(text, r, "[", &format!("]{{{key}={value}}}"))
}

fn format(text: &mut String, range: Range<usize>, cmd: Cmd) -> Range<usize> {
    if let Some(marker) = marker(cmd) {
        let mut r = word(text, range);
        let stars = text[..r.start]
            .bytes()
            .rev()
            .take_while(|b| *b == b'*')
            .count()
            .min(text[r.end..].bytes().take_while(|b| *b == b'*').count());
        if text[..r.start].ends_with(marker)
            && text[r.end..].starts_with(marker)
            && (cmd != Cmd::NoteItalic || stars % 2 == 1)
        {
            text.replace_range(r.end..r.end + marker.len(), "");
            text.replace_range(r.start - marker.len()..r.start, "");
            r.start -= marker.len();
            r.end -= marker.len();
            return r;
        }
        return wrap(text, r, marker, marker);
    }
    if let Some(p) = prefix(cmd) {
        let r = line_range(text, range);
        let value = text[r.clone()]
            .split_inclusive('\n')
            .enumerate()
            .map(|(i, line)| {
                let trimmed = line.trim_start_matches([' ', '\t']);
                let indent = &line[..line.len() - trimmed.len()];
                let line_body = trimmed.trim_end_matches(['\r', '\n']);
                let body = note::blocks(line_body)
                    .first()
                    .map_or(line_body, |b| match b.kind {
                        Kind::Heading(_) | Kind::Item(..) | Kind::Task(..) | Kind::Quote => b.body,
                        _ => line_body,
                    });
                let prefix = if cmd == Cmd::NoteNumbers {
                    format!("{}. ", i + 1)
                } else {
                    p.to_owned()
                };
                format!("{indent}{prefix}{body}{}", &trimmed[line_body.len()..])
            })
            .collect::<String>();
        return replace(text, r, if value.is_empty() { p } else { &value });
    }
    match cmd {
        Cmd::NoteFence | Cmd::NoteDisplay => {
            let r = line_range(text, range);
            let fence = if cmd == Cmd::NoteFence { "```" } else { "$$" };
            wrap(text, r, &format!("{fence}\n"), &format!("\n{fence}"))
        }
        Cmd::NoteRule => {
            let pos = line_range(text, range).end;
            replace(text, pos..pos, "\n---\n")
        }
        Cmd::NoteLeft | Cmd::NoteCenter | Cmd::NoteRight => {
            let r = block_at(text, range.start);
            let pos = r.end;
            let attr = match cmd {
                Cmd::NoteCenter => "{align=center}",
                Cmd::NoteRight => "{align=right}",
                _ => "{align=left}",
            };
            if let Some((_, old)) = text[r.clone()].rsplit_once('\n')
                && matches!(old, "{align=center}" | "{align=right}" | "{align=left}")
            {
                text.replace_range(pos - old.len()..pos, attr);
            } else {
                text.insert_str(pos, &format!("\n{attr}"));
            }
            range.start.min(text.len())..range.end.min(text.len())
        }
        Cmd::NoteClear => {
            let mut r = word(text, range);
            for m in ["***", "**", "~~", "*", "_", "`", "$"] {
                if text[..r.start].ends_with(m) && text[r.end..].starts_with(m) {
                    r.start -= m.len();
                    r.end += m.len();
                    break;
                }
            }
            if text[..r.start].ends_with('[')
                && let Some(tail) = text[r.end..].strip_prefix("]{")
                && let Some(close) = tail.find('}')
            {
                r.start -= 1;
                r.end += close + 3;
            }
            let value = note::clear_inline(&text[r.clone()]);
            replace(text, r, &value)
        }
        Cmd::NoteSmaller | Cmd::NoteLarger => {
            let r = word(text, range);
            let size = note::runs(&text[line_range(text, r.clone())])
                .iter()
                .find(|v| {
                    let part = note::source_range(text, v.text);
                    part.start <= r.start && part.end >= r.end
                })
                .and_then(|v| v.style.size)
                .unwrap_or(1.0);
            let next = if cmd == Cmd::NoteLarger {
                size * 1.2
            } else {
                size / 1.2
            };
            attribute(text, r, "size", &format!("{:.2}", next.clamp(0.25, 8.0)))
        }
        _ => range,
    }
}

impl NovaplotApp {
    pub(super) fn note_command(&mut self, cmd: Cmd, ctx: &egui::Context) -> Result<String, String> {
        let Some((_, Tab::Note(n))) = self.front_tab() else {
            return Err("Open a note first.".to_owned());
        };
        let note = &self.session.project.notes[n];
        let id = note_view::note_edit_id(note.doc.id);
        let mut text = ctx.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| {
            ctx.data_mut(|d| d.insert_temp(id, note.text.clone()));
            note.text.clone()
        });
        let range = selection(ctx, id, &text);
        let tokens = crate::theme::tokens(ctx);
        let picker = match cmd {
            Cmd::NoteLink => Some(Picker::Link {
                query: String::new(),
                row: 0,
                typed: false,
            }),
            Cmd::NoteSize => Some(Picker::Size(1.0)),
            Cmd::NoteHighlight | Cmd::NoteColor => Some(Picker::Colour {
                bg: cmd == Cmd::NoteHighlight,
                value: if cmd == Cmd::NoteHighlight {
                    tokens.selection
                } else {
                    tokens.accent
                },
            }),
            _ => None,
        };
        if let Some(p) = picker {
            ctx.data_mut(|d| {
                d.insert_temp(id.with("picker"), p);
                d.insert_temp(id.with("target"), range);
            });
        } else {
            let selected = format(&mut text, range, cmd);
            select(ctx, id, &text, selected);
        }
        save_draft(ctx, id, text);
        Ok(String::new())
    }

    pub(super) fn note_active(&self, ctx: &egui::Context, cmd: Cmd) -> bool {
        if !matches!(
            cmd,
            Cmd::NoteH1
                | Cmd::NoteH2
                | Cmd::NoteH3
                | Cmd::NoteParagraph
                | Cmd::NoteBold
                | Cmd::NoteItalic
                | Cmd::NoteStrike
                | Cmd::NoteCode
                | Cmd::NoteMath
        ) {
            return false;
        }
        let Some((_, Tab::Note(n))) = self.front_tab() else {
            return false;
        };
        let note = &self.session.project.notes[n];
        let id = note_view::note_edit_id(note.doc.id);
        let draft = ctx.data(|d| d.get_temp::<String>(id));
        let text = draft.as_deref().unwrap_or(&note.text);
        let at = selection(ctx, id, text).start;
        let Some(b) = note::blocks(text).into_iter().find(|b| b.range.end >= at) else {
            return false;
        };
        match cmd {
            Cmd::NoteH1 => b.kind == Kind::Heading(1),
            Cmd::NoteH2 => b.kind == Kind::Heading(2),
            Cmd::NoteH3 => b.kind == Kind::Heading(3),
            Cmd::NoteParagraph => b.kind == Kind::Paragraph,
            Cmd::NoteBold | Cmd::NoteItalic | Cmd::NoteStrike | Cmd::NoteCode | Cmd::NoteMath => {
                note::runs(b.body).iter().any(|r| {
                    let range = note::source_range(text, r.text);
                    range.start <= at
                        && at <= range.end
                        && match cmd {
                            Cmd::NoteBold => r.style.bold,
                            Cmd::NoteItalic => r.style.italic,
                            Cmd::NoteStrike => r.style.strike,
                            Cmd::NoteCode => r.kind == note::Inline::Code,
                            _ => r.kind == note::Inline::Equation,
                        }
                })
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_commands_change_only_the_source_range() {
        let mut text =
            "α\r\n[value]{future=yes  color=#ffffff size=1.5}\r\n[[Book/Sheet|label]]".to_owned();
        let original = text.clone();
        let at = text.find("value").unwrap();
        let r = at..at + 5;
        let selected = format(&mut text, r.clone(), Cmd::NoteBold);
        assert_eq!(text, original.replace("value", "**value**"));
        let selected = format(&mut text, selected, Cmd::NoteBold);
        assert_eq!(text, original);
        attribute(&mut text, selected, "color", "#c0392b");
        assert_eq!(text, original.replace("#ffffff", "#c0392b"));
        let mut cleared = text.clone();
        format(&mut cleared, r, Cmd::NoteClear);
        assert_eq!(cleared, "α\r\n[value]{future=yes}\r\n[[Book/Sheet|label]]");
        let i = text.find('α').unwrap();
        format(&mut text, i..i, Cmd::NoteH2);
        assert!(text.starts_with("## α\r\n"));
        assert_eq!(note::links(&text), ["Book/Sheet"]);
    }
}
