//! In-place editing of texts on the graph canvas (QOL-54).
//!
//! A double-click on the graph title, an axis title, a free text or the text of an annotation
//! opens a text field over the drawn text, at its size and rotation (multiples of 90°), showing
//! the markup source (`x^{2}`, `**bold**` …). Enter or a click elsewhere keeps the text (one
//! undo step), Shift+Enter starts a new line where the text allows it, Esc cancels. Other
//! rotations fall back to the format popup.
//!
//! While editing (QOL-84), `Ctrl/⌘+B`, `Ctrl/⌘+I`, `Ctrl/⌘+=` and `Ctrl/⌘+Shift+=` put the
//! marked part in bold, italic, subscript or superscript markup, or take it off again; the
//! `Ω` button next to the field opens the [`crate::symbol_picker`].

use egui::text::{CCursor, CCursorRange, LayoutJob};
use egui::{FontId, Id, Key, KeyboardShortcut, Modifiers, Pos2, Rect, Shape, Stroke, Vec2};
use novaplot_core::props::{Inspect, ObjectPath, PropKind, Value};
use novaplot_plot::Graph;
use novaplot_render::kurbo::{self, Point};

/// Padding around the text inside the field, in screen points.
const PAD: f32 = 3.0;

/// A text being edited in place on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct TextEditing {
    /// The object whose `text` property is edited (`title`, `text:N`,
    /// `layer:L/axes/<side>/title` or `shape:N/text`).
    pub path: ObjectPath,
    /// The text being edited (markup source).
    pub text: String,
    /// The text when editing started (unchanged text is not written).
    pub original: String,
    /// Where the text is drawn, in page points.
    pub at: kurbo::Rect,
    /// Quarter turns counter-clockwise the text is drawn at (0–3).
    pub quarter: u8,
    /// Font size in points.
    pub size: f64,
    /// Shift+Enter inserts a line break.
    pub multiline: bool,
    /// Page point of the double-click: the caret is placed there on the first frame.
    pub click: Option<Point>,
    /// The text field still has to take the keyboard focus.
    pub focus: bool,
    /// The search text of the open symbol picker (`None` while it is closed).
    pub symbols: Option<String>,
    /// The symbol picker's search field still has to take the keyboard focus.
    symbols_focus: bool,
}

/// A format the editor's shortcuts switch on or off around the marked text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// `**…**` (`Ctrl/⌘+B`).
    Bold,
    /// `*…*` (`Ctrl/⌘+I`).
    Italic,
    /// `_{…}` (`Ctrl/⌘+=`).
    Subscript,
    /// `^{…}` (`Ctrl/⌘+Shift+=`, also `Ctrl/⌘++`).
    Superscript,
}

impl Format {
    /// Opening and closing markup.
    fn markers(self) -> (&'static str, &'static str) {
        match self {
            Self::Bold => ("**", "**"),
            Self::Italic => ("*", "*"),
            Self::Subscript => ("_{", "}"),
            Self::Superscript => ("^{", "}"),
        }
    }

    /// The format `key` with `modifiers` applies while editing, if any.
    pub fn of_key(key: Key, modifiers: Modifiers) -> Option<Self> {
        if !modifiers.command || modifiers.alt {
            return None;
        }
        match key {
            Key::B if !modifiers.shift => Some(Self::Bold),
            Key::I if !modifiers.shift => Some(Self::Italic),
            Key::Equals if modifiers.shift => Some(Self::Superscript),
            Key::Equals => Some(Self::Subscript),
            // Shift+= gives `+` on many layouts.
            Key::Plus => Some(Self::Superscript),
            _ => None,
        }
    }
}

/// `true` if `shortcut` is one of the editor's format keys: while a text is edited on the
/// graph, the window leaves these keys to the editor.
pub fn is_format_shortcut(shortcut: &KeyboardShortcut) -> bool {
    Format::of_key(shortcut.logical_key, shortcut.modifiers).is_some()
}

/// `t` ends with the marker `m` (a lone `*` is not the end of `**`, but of `***`).
fn ends_with_marker(t: &str, m: &str) -> bool {
    t.ends_with(m) && !(m == "*" && t.ends_with("**") && !t.ends_with("***"))
}

/// `t` starts with the marker `m` (a lone `*` is not the start of `**`, but of `***`).
fn starts_with_marker(t: &str, m: &str) -> bool {
    t.starts_with(m) && !(m == "*" && t.starts_with("**") && !t.starts_with("***"))
}

/// Switches `format` on or off for the characters `start..end` of `text` (char indices, in
/// either order): markup around or just inside the marked part is removed, else the part is
/// wrapped in it (with nothing marked, the markers are put around the caret). Returns the new
/// text and the new marked range (the same characters, without the markers).
pub fn toggle_format(
    text: &str,
    start: usize,
    end: usize,
    format: Format,
) -> (String, usize, usize) {
    let (open, close) = format.markers();
    let (no, nc) = (open.chars().count(), close.chars().count());
    let chars: Vec<char> = text.chars().collect();
    let (a, b) = (
        start.min(end).min(chars.len()),
        start.max(end).min(chars.len()),
    );
    let part = |x: usize, y: usize| chars[x..y].iter().collect::<String>();
    let (before, inner, after) = (part(0, a), part(a, b), part(b, chars.len()));
    if b - a >= no + nc && starts_with_marker(&inner, open) && ends_with_marker(&inner, close) {
        let kept = part(a + no, b - nc);
        return (format!("{before}{kept}{after}"), a, b - no - nc);
    }
    if ends_with_marker(&before, open) && starts_with_marker(&after, close) {
        let before = part(0, a - no);
        let after = part(b + nc, chars.len());
        return (format!("{before}{inner}{after}"), a - no, b - no);
    }
    (
        format!("{before}{open}{inner}{close}{after}"),
        a + no,
        b + no,
    )
}

/// Replaces the characters `start..end` of `text` (either order) by `insert`; returns the new
/// text and the caret after the insertion.
fn replace_range(text: &str, start: usize, end: usize, insert: &str) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let (a, b) = (
        start.min(end).min(chars.len()),
        start.max(end).min(chars.len()),
    );
    let before: String = chars[..a].iter().collect();
    let after: String = chars[b..].iter().collect();
    (
        format!("{before}{insert}{after}"),
        a + insert.chars().count(),
    )
}

/// What became of the edit this frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Still editing.
    Editing,
    /// Enter or a click elsewhere: keep this text.
    Commit(String),
    /// Esc: drop the edit.
    Cancel,
}

/// Quarter turns of an axis title on side `side` (as the scene draws it), `None` for axes the
/// scene lays out otherwise (polar, ternary, 3D).
fn axis_title_quarter(side: &str) -> Option<u8> {
    match side {
        "bottom" | "top" => Some(0),
        "left" => Some(1),
        "right" => Some(3),
        _ => None,
    }
}

/// Quarter turns for `degrees` counter-clockwise, `None` unless it is a multiple of 90°.
fn quarter_of(degrees: f64) -> Option<u8> {
    let q = (degrees / 90.0).round();
    ((degrees - q * 90.0).abs() < 0.5).then(|| q.rem_euclid(4.0) as u8)
}

impl TextEditing {
    /// Starts editing the text part at `path` (as picked on the canvas), drawn in `at` (page
    /// points), with the caret where the double-click at `click` was. `None` when the part is
    /// not an editable text or is drawn at an angle the field cannot follow.
    pub fn start(graph: &Graph, path: &ObjectPath, at: kurbo::Rect, click: Point) -> Option<Self> {
        let segs = path.0.as_slice();
        let quarter = match segs {
            [t] if t == "title" || t.starts_with("text:") => None,
            [s, t] if s.starts_with("shape:") && t == "text" => Some(0),
            [l, axes, side, t] if l.starts_with("layer:") && axes == "axes" && t == "title" => {
                Some(axis_title_quarter(side)?)
            }
            _ => return None,
        };
        let obj: &dyn Inspect = path.resolve(graph)?;
        let spec = obj.props().iter().find(|p| p.key == "text")?;
        let PropKind::Text { multiline } = spec.kind else {
            return None;
        };
        let Some(Value::Text(text)) = obj.get("text") else {
            return None;
        };
        let quarter = match quarter {
            Some(q) => q,
            None => match obj.get("rotation")? {
                Value::Float(r) => quarter_of(r)?,
                Value::Int(r) => quarter_of(r as f64)?,
                _ => return None,
            },
        };
        let size = obj
            .children()
            .into_iter()
            .find(|(seg, _)| seg == "font")
            .and_then(|(_, f)| match f.get("size") {
                Some(Value::Float(s)) => Some(s),
                _ => None,
            })
            .unwrap_or(10.0);
        Some(Self {
            path: path.clone(),
            original: text.clone(),
            text,
            at,
            quarter,
            size,
            multiline,
            click: Some(click),
            focus: true,
            symbols: None,
            symbols_focus: false,
        })
    }

    /// The marked characters of the field `id` (char indices; the caret twice when nothing
    /// is marked, the end of the text before the field was shown).
    fn marked(&self, ctx: &egui::Context, id: Id) -> (usize, usize) {
        let n = self.text.chars().count();
        egui::TextEdit::load_state(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .map_or((n, n), |r| (r.secondary.index.0, r.primary.index.0))
    }

    /// Marks the characters `start..end` in the field `id`.
    fn mark(ctx: &egui::Context, id: Id, start: usize, end: usize) {
        let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(start),
            CCursor::new(end),
        )));
        state.store(ctx, id);
    }

    /// Switches `format` on or off for the marked part of the field `id`.
    pub fn apply_format(&mut self, ctx: &egui::Context, id: Id, format: Format) {
        let (a, b) = self.marked(ctx, id);
        let (text, a, b) = toggle_format(&self.text, a, b, format);
        self.text = text;
        Self::mark(ctx, id, a, b);
    }

    /// Inserts `symbol` at the caret of the field `id` (replacing the marked part).
    pub fn insert(&mut self, ctx: &egui::Context, id: Id, symbol: &str) {
        let (a, b) = self.marked(ctx, id);
        let (text, caret) = replace_range(&self.text, a, b, symbol);
        self.text = text;
        Self::mark(ctx, id, caret, caret);
    }

    /// Clockwise screen angle in radians (egui's convention).
    fn angle(&self) -> f32 {
        -f32::from(self.quarter) * std::f32::consts::FRAC_PI_2
    }

    /// Shows the text field over the text; `to_screen` maps page points, `k` is screen points
    /// per page point.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        id: Id,
        to_screen: &dyn Fn(Point) -> Pos2,
        k: f32,
    ) -> Outcome {
        let drawn = Rect::from_min_max(
            to_screen(self.at.origin()),
            to_screen(Point::new(self.at.x1, self.at.y1)),
        );
        let centre = drawn.center();
        let upright = self.quarter.is_multiple_of(2);
        // Length along and across the reading direction of the drawn text.
        let (along, across) = if upright {
            (drawn.width(), drawn.height())
        } else {
            (drawn.height(), drawn.width())
        };
        let font = FontId::proportional((self.size as f32 * k).max(6.0));
        let color = ui.visuals().text_color();
        let layout = |text: &str| {
            ui.painter().layout_job(LayoutJob::simple(
                text.to_owned(),
                font.clone(),
                color,
                f32::INFINITY,
            ))
        };
        let shown = layout(if self.text.is_empty() {
            " "
        } else {
            &self.text
        })
        .size();
        let field = Vec2::new(
            shown.x.max(along) + 2.0 * PAD + font.size,
            shown.y.max(across) + 2.0 * PAD,
        );
        let sense = Rect::from_center_size(
            centre,
            if upright {
                field
            } else {
                Vec2::new(field.y, field.x)
            },
        );

        // Enter keeps the text (Shift+Enter is the line break of the field), Esc cancels.
        let focused = ui.memory(|m| m.has_focus(id));
        let enter = focused
            && ui.input_mut(|i| {
                let before = i.events.len();
                i.events.retain(|e| {
                    !matches!(e, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                        if !modifiers.shift)
                });
                i.events.len() != before
            });
        let esc = ui.input(|i| i.key_pressed(Key::Escape));
        // Format keys wrap the marked part in markup (the window leaves them to the field).
        if focused {
            let formats: Vec<Format> = ui.input_mut(|i| {
                let mut found = Vec::new();
                i.events.retain(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed,
                        modifiers,
                        ..
                    } => match Format::of_key(*key, *modifiers) {
                        Some(f) => {
                            if *pressed {
                                found.push(f);
                            }
                            false
                        }
                        None => true,
                    },
                    _ => true,
                });
                found
            });
            for f in formats {
                self.apply_format(ui.ctx(), id, f);
            }
        }

        let mut layouter = |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            ui.painter().layout_job(LayoutJob::simple(
                buf.as_str().to_owned(),
                font.clone(),
                color,
                f32::INFINITY,
            ))
        };
        let edit = if self.multiline {
            egui::TextEdit::multiline(&mut self.text)
                .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                .desired_rows(1)
        } else {
            egui::TextEdit::singleline(&mut self.text)
        };
        let edit = edit
            .id(id)
            .font(font.clone())
            .layouter(&mut layouter)
            .margin(PAD)
            .min_size(sense.size())
            .desired_width(sense.width() - 2.0 * PAD)
            .horizontal_align(egui::Align::Center)
            .vertical_align(egui::Align::Center);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(sense));
        if !upright {
            // The field takes the keys and clicks; the rotated text is painted below.
            child.set_opacity(0.0);
        }
        let out = edit.show(&mut child);
        let resp = out.response.response.clone();
        if self.focus {
            resp.request_focus();
            self.focus = false;
        }
        let galley_size = out.galley.size();
        let rot = Vec2::angled(self.angle());
        let turn = |v: Vec2| Vec2::new(v.x * rot.x - v.y * rot.y, v.x * rot.y + v.y * rot.x);
        let unturn = |v: Vec2| Vec2::new(v.x * rot.x + v.y * rot.y, -v.x * rot.y + v.y * rot.x);
        // Galley point → screen when painted rotated about the centre.
        let to_field = |p: Vec2| centre + turn(p - galley_size / 2.0);

        // Caret where the double-click was, as a share of the drawn text's length (the drawn
        // text is rendered markup, the field shows the source).
        if let Some(click) = self.click.take() {
            let v = unturn(to_screen(click) - centre);
            let local = Vec2::new(
                (v.x / along.max(1.0) + 0.5) * galley_size.x,
                (v.y / across.max(1.0) + 0.5) * galley_size.y,
            );
            let caret = out.galley.cursor_from_pos(local);
            let mut state = out.state.clone();
            state.cursor.set_char_range(Some(CCursorRange::one(caret)));
            state.store(ui.ctx(), id);
        }

        if !upright {
            let painter = ui.painter();
            let corners: Vec<Pos2> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|(x, y)| centre + turn(Vec2::new(x * field.x, y * field.y) / 2.0))
                .collect();
            let visuals = ui.visuals();
            painter.add(Shape::convex_polygon(
                corners,
                visuals.text_edit_bg_color(),
                visuals.selection.stroke,
            ));
            painter.add(
                egui::epaint::TextShape::new(to_field(Vec2::ZERO), out.galley.clone(), color)
                    .with_angle(self.angle()),
            );
            if let Some(range) = out.cursor_range {
                let r = out.galley.pos_from_cursor(range.primary);
                painter.line_segment(
                    [
                        to_field(r.center_top().to_vec2()),
                        to_field(r.center_bottom().to_vec2()),
                    ],
                    Stroke::new(2.0, visuals.text_cursor.stroke.color),
                );
            }
        }

        // The symbol button right of the field, and the picker below it while it is open.
        let button_rect =
            Rect::from_min_size(sense.right_top() + Vec2::new(3.0, 0.0), Vec2::splat(20.0));
        let button = ui
            .new_child(egui::UiBuilder::new().max_rect(button_rect))
            .add(egui::Button::new("Ω").selected(self.symbols.is_some()))
            .on_hover_text(
                "Insert a symbol: Greek letters, ° ± × · µ Å ≤ ≥ → … (searchable by name)",
            );
        if button.clicked() {
            self.symbols = match self.symbols {
                Some(_) => None,
                None => Some(String::new()),
            };
            self.symbols_focus = self.symbols.is_some();
            self.focus = self.symbols.is_none();
        }
        let mut picker = None;
        if let Some(query) = self.symbols.as_mut() {
            let at = Pos2::new(sense.left(), sense.bottom().max(button_rect.bottom()) + 4.0);
            let (chosen, rect) = crate::symbol_picker::show(
                ui.ctx(),
                id.with("symbols"),
                at,
                query,
                std::mem::take(&mut self.symbols_focus),
            );
            picker = Some(rect);
            if let Some(symbol) = chosen {
                self.insert(ui.ctx(), id, symbol);
                self.symbols = None;
                self.focus = true;
            }
        }
        // A press on the button or the picker takes the focus from the field but belongs to
        // the edit; a press anywhere else ends it.
        let chrome = |p: Pos2| button_rect.contains(p) || picker.is_some_and(|r| r.contains(p));
        // (The focus may go with the press or the release; the pointer is still there.)
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let pressed_outside = ui.input(|i| i.pointer.any_pressed())
            && pointer.is_some_and(|p| !chrome(p) && !sense.contains(p));

        if esc && self.symbols.is_some() {
            // Esc closes the picker first.
            self.symbols = None;
            self.focus = true;
            Outcome::Editing
        } else if esc {
            Outcome::Cancel
        } else if enter
            || (resp.lost_focus() && !pointer.is_some_and(chrome))
            || (!resp.has_focus() && !self.focus && pressed_outside)
        {
            Outcome::Commit(self.text.clone())
        } else {
            Outcome::Editing
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_format_wraps_and_unwraps() {
        let t = |s: &str, a, b, f| toggle_format(s, a, b, f);
        // Wrapping a marked part keeps it marked.
        assert_eq!(t("a b", 2, 3, Format::Bold), ("a **b**".into(), 4, 5));
        assert_eq!(t("x2", 1, 2, Format::Subscript), ("x_{2}".into(), 3, 4));
        assert_eq!(t("x2", 2, 1, Format::Superscript), ("x^{2}".into(), 3, 4));
        // Nothing marked: the markers around the caret.
        assert_eq!(t("x", 1, 1, Format::Superscript), ("x^{}".into(), 3, 3));
        // Off again: markers around the marked part, or marked with it.
        assert_eq!(t("a **b**", 4, 5, Format::Bold), ("a b".into(), 2, 3));
        assert_eq!(t("a **b**", 2, 7, Format::Bold), ("a b".into(), 2, 3));
        assert_eq!(t("x_{2}", 3, 4, Format::Subscript), ("x2".into(), 1, 2));
        // Italic is not the half of bold, but is found next to it.
        assert_eq!(t("**b**", 2, 3, Format::Italic), ("***b***".into(), 3, 4));
        assert_eq!(t("***b***", 3, 4, Format::Italic), ("**b**".into(), 2, 3));
        assert_eq!(t("*b*", 1, 2, Format::Italic), ("b".into(), 0, 1));
        // Characters, not bytes.
        assert_eq!(t("µm", 0, 1, Format::Italic), ("*µ*m".into(), 1, 2));
    }

    #[test]
    fn format_keys() {
        let cmd = Modifiers::COMMAND;
        assert_eq!(Format::of_key(Key::B, cmd), Some(Format::Bold));
        assert_eq!(Format::of_key(Key::I, cmd), Some(Format::Italic));
        assert_eq!(Format::of_key(Key::Equals, cmd), Some(Format::Subscript));
        let shift = cmd | Modifiers::SHIFT;
        assert_eq!(
            Format::of_key(Key::Equals, shift),
            Some(Format::Superscript)
        );
        assert_eq!(Format::of_key(Key::Plus, shift), Some(Format::Superscript));
        assert_eq!(Format::of_key(Key::B, Modifiers::NONE), None);
        assert_eq!(Format::of_key(Key::B, cmd | Modifiers::ALT), None);
        assert_eq!(replace_range("ab", 1, 1, "°"), ("a°b".into(), 2));
        assert_eq!(replace_range("abc", 2, 1, "µ"), ("aµc".into(), 2));
    }
}
